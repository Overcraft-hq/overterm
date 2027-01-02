//! What else is run in a root besides a plan: an init, a validate, its tests. Each is shown
//! where the plans are, and nothing of them runs by itself.
//!
//! - **An init is asked about each time**, with all that it gets from elsewhere
//!   (`Checkout::fetches`): those are programs, and code that a plan runs.
//! - **A test that makes real things is asked about each time**, with what it reaches, and
//!   on production its root's name is typed.
//! - A yes is to what was shown: all of it is read again after it, and where it is another by
//!   then the person is asked again.

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui::{Context, Window};
use overterm_field::here;
use overterm_terraform::apply::Question;
use overterm_terraform::carried::Carried;
use overterm_terraform::diagnostic::Validation;
use overterm_terraform::fetch::Fetches;
use overterm_terraform::marked::Judged;
use overterm_terraform::testing::Reach;
use overterm_terraform_run::session::{InitRun, Place, TestRun};
use overterm_terraform_run::{Opened, no_init, no_test};

use crate::known::Shared;
use crate::plan::{PlanView, Shows, scope, sentence};
use crate::reading::{Overview, name};
use crate::state::StateRead;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Job {
    Init,
    Validate,
    /// One file, or all of them.
    Test(Option<String>),
    /// What is in the state: with the values, or its addresses alone where these would start
    /// providers that the repository brings.
    State,
    /// With the values all the same, once the person has said yes to those.
    Values,
}

/// What a person has pressed it for.
#[derive(Clone)]
pub(crate) struct Wanted {
    pub overview: Arc<Overview>,
    pub path: String,
    /// With values: a mark may be on one of them.
    pub files: Vec<String>,
    /// With the backend's settings.
    pub settings: Vec<String>,
    pub job: Job,
}

/// What they were shown in the question, for their yes.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Told {
    fetches: Option<Fetches>,
    carried: Option<Carried>,
    reaches: BTreeSet<Reach>,
    is_production: bool,
}

enum Went {
    Asks(Box<Question>, Told),
    Init(InitRun),
    Checked(Validation),
    Test(TestRun),
    State(StateRead),
}

impl PlanView {
    /// `yes` is what they have just said yes to.
    pub fn run(
        &mut self,
        wanted: Wanted,
        yes: Option<Told>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = name(&wanted.path);
        let words = match wanted.job {
            Job::Init => format!("Looking what {root} needs…"),
            Job::Validate => format!("Validating {root}…"),
            Job::Test(_) => format!("Looking what the tests of {root} do…"),
            Job::State | Job::Values => format!("Reading the state of {root}…"),
        };
        self.show(Shows::Starting(words), cx);
        let shared = self.app.read(cx).shared.clone();
        let went = {
            let wanted = wanted.clone();
            cx.background_executor().spawn(async move { go(&shared, &wanted, yes).await })
        };
        // Let go of, a validate ends.
        self.starting = Some(cx.spawn_in(window, async move |this, cx| {
            let went = went.await;
            let _ = here::update(&this, cx, |this, window, cx| {
                this.starting = None;
                let shows = match went {
                    Err(why) => Shows::Refused(root, why),
                    Ok(Went::Init(run)) => {
                        this.is_setting_up = true;
                        this.was_asked(&Opened::Init(run.clone()), &wanted);
                        Shows::Init(run, wanted)
                    }
                    Ok(Went::Checked(validation)) => Shows::Checked(validation, wanted),
                    Ok(Went::Test(run)) => {
                        this.was_asked(&Opened::Test(run.clone()), &wanted);
                        Shows::Test(run, wanted)
                    }
                    Ok(Went::State(read)) => {
                        this.show(Shows::State(read, wanted), cx);
                        return this.set_lines(cx);
                    }
                    Ok(Went::Asks(question, told)) => {
                        this.shows = Shows::Nothing;
                        return this.ask_first(&question, told, wanted, window, cx);
                    }
                };
                this.show(shows, cx);
            });
        }));
    }

    fn ask_first(
        &mut self,
        question: &Question,
        mut told: Told,
        wanted: Wanted,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let answered =
            move |this: &mut Self, yes: bool, window: &mut Window, cx: &mut Context<Self>| {
                if !yes {
                    return;
                }
                if let Some(carried) = told.carried.take() {
                    this.session(cx).agreed().add(&carried);
                }
                this.run(wanted, Some(told), window, cx);
            };
        self.question(question, None, answered, window, cx);
    }
}

pub(crate) const IS_INITIALISING: &str =
    "An init of this root is on its way: press again once it is done.";

async fn go(shared: &Shared, wanted: &Wanted, yes: Option<Told>) -> Result<Went, String> {
    let Wanted { overview, path, files, settings, job } = wanted;
    let gone = || format!("{} can’t be read.", name(path));
    let said = |why: &dyn std::fmt::Display| sentence(&why.to_string());
    let checkout = &overview.checkout;
    let root = checkout.root(path).ok_or_else(gone)?;
    let (place, folder) = (overview.place(path, &root), overview.folder(path));
    let named: Vec<String> = files.iter().chain(settings).cloned().collect();
    let judged = overview.judge(shared, path, None, &named);
    let is_production = judged.mark().is_production;
    let program = || shared.program(&folder, root.wanted.pin.is_some());
    let going = shared.session.last_init(&place).filter(|it| !it.is_over());
    match job {
        // Any other needs what it is getting.
        _ if going.is_some() && *job != Job::Init => Err(IS_INITIALISING.to_owned()),
        Job::Init => {
            if let Some(going) = going.filter(|it| it.has_backend()) {
                return Ok(Went::Init(going));
            }
            if let Some(why) = no_init(&root) {
                return Err(said(&why));
            }
            let fetches = checkout.fetches(&folder).ok_or_else(gone)?;
            let carried = shared.before_init(&folder);
            let question = init_question(&fetches, carried.as_ref(), settings, &judged, &place);
            let (fetches, reaches) = (Some(fetches), BTreeSet::new());
            let told = Told { fetches, carried, reaches, is_production };
            if yes.as_ref() != Some(&told) {
                return Ok(Went::Asks(Box::new(question), told));
            }
            // The line can be long, and what it gets is another by another's hand.
            let look = {
                let (shared, overview, folder) = (shared.clone(), overview.clone(), folder.clone());
                let agreed = told.fetches;
                Box::new(move || {
                    let gets = overview.checkout.fetches(&folder);
                    match gets == agreed && shared.before_init(&folder).is_none() {
                        true => Ok(None),
                        false => {
                            Err("what it gets isn't what was agreed to: nothing was run, init \
                                      again"
                                .to_owned())
                        }
                    }
                })
            };
            let run = shared.session.init(&program().await?, &root, place, settings, look).await;
            run.map(Went::Init).map_err(|why| said(&why))
        }
        Job::Validate => {
            // First: it may take long to find, and nothing starts long after the look.
            let program = program().await?;
            if let Some(carried) = shared.carried(&folder, false) {
                let question = Question {
                    title: format!("Start the providers of {}?", name(path)),
                    scope: scope(&judged, &place),
                    lines: vec![
                        "You validate it, not an agent. A validate asks the root’s providers what \
                         they know, without your credentials."
                            .to_owned(),
                        carries(&carried),
                    ],
                    typed: None,
                    moves: None,
                    button: "Validate",
                    is_production,
                    is_destructive: false,
                };
                let told = Told { carried: Some(carried), ..Told::default() };
                return Ok(Went::Asks(Box::new(question), told));
            }
            program.validate().await.map(Went::Checked).map_err(|why| said(&why))
        }
        Job::State | Job::Values => {
            let program = program().await?;
            let carried = shared.carried(&folder, true);
            if *job == Job::Values
                && let Some(carried) = carried
            {
                let question = Question {
                    title: format!("Start the providers of {}?", name(path)),
                    scope: scope(&judged, &place),
                    lines: vec![
                        "The state’s values are read by its providers, with your credentials. \
                         Nothing is changed."
                            .to_owned(),
                        carries(&carried),
                    ],
                    typed: None,
                    moves: None,
                    button: "Read Values",
                    is_production,
                    is_destructive: false,
                };
                let told = Told { carried: Some(carried), ..Told::default() };
                return Ok(Went::Asks(Box::new(question), told));
            }
            let has_values = carried.is_none();
            let read = StateRead::read(shared, &program, &root, place, has_values).await;
            read.map(Went::State)
        }
        Job::Test(only) => {
            if let Some(going) = shared.session.last_test(&place).filter(|it| !it.is_over()) {
                return Ok(Went::Test(going));
            }
            if let Some(why) = no_test(&root) {
                return Err(said(&why));
            }
            // First: it may take long to find. All that is looked at here is so right before
            // the test starts, and the person may have marked the root since.
            let program = program().await?;
            let judged = overview.judge(shared, path, None, &named);
            let is_production = judged.mark().is_production;
            let tests = checkout.tests(&folder, only.as_deref());
            let tests = tests.filter(|it| !it.files.is_empty());
            let reaches = tests.ok_or("There is no such test here any more.")?.reaches();
            let is_real = !reaches.is_empty();
            if is_real && judged.mark().is_writable == Some(false) {
                return Err("terraform.roots says that nothing is written in this root \
                            (“writable” is false), and these tests make real things."
                    .to_owned());
            }
            let carried = shared.carried(&folder, is_real);
            let told = Told { carried, reaches, is_production, fetches: None };
            let must_ask = is_real || told.carried.is_some();
            if must_ask && yes.as_ref() != Some(&told) {
                let question = test_question(&told, &judged, &place);
                return Ok(Went::Asks(Box::new(question), told));
            }
            // It reads once more what they reach, and refuses what wasn't said.
            let run = shared.session.test(
                &program,
                &root,
                checkout,
                place,
                only.as_deref(),
                &told.reaches,
            );
            run.await.map(Went::Test).map_err(|why| said(&why))
        }
    }
}

/// One yes is for all that start them, so it says so.
fn carries(carried: &Carried) -> String {
    format!(
        "{carried} Your yes is for your plans too, which give them your credentials, and for the \
         tools of your agents."
    )
}

fn indented<T: ToString>(all: impl IntoIterator<Item = T>) -> impl Iterator<Item = String> {
    all.into_iter().map(|it| format!("  {}", it.to_string()))
}

fn init_question(
    fetches: &Fetches,
    carried: Option<&Carried>,
    settings: &[String],
    judged: &Judged,
    place: &Place,
) -> Question {
    let mut lines = vec![
        "An init downloads what the root needs into its .terraform, and asks its backend with your \
         credentials. It changes no state, and leaves the lock file as it is."
            .to_owned(),
    ];
    lines.extend(fetches.refused_by_the_lock());
    if !settings.is_empty() {
        let named: Vec<_> = settings.iter().map(|it| name(it)).collect();
        lines.push(format!("The backend’s settings are from {}.", named.join(", ")));
    }
    if fetches.is_nothing() {
        lines.push("It needs nothing from elsewhere.".to_owned());
    } else {
        lines.push("It gets:".to_owned());
        lines.extend(indented(fetches.lines()));
    }
    if !fetches.modules.is_empty() {
        lines.push(
            "What those modules take themselves isn’t known before they are here.".to_owned(),
        );
    }
    lines.extend(carried.map(carries));
    lines.extend(judged.words());
    Question {
        title: format!("Init {}?", name(&place.root)),
        scope: scope(judged, place),
        lines,
        typed: None,
        moves: None,
        button: "Init",
        is_production: judged.mark().is_production,
        is_destructive: false,
    }
}

fn test_question(told: &Told, judged: &Judged, place: &Place) -> Question {
    /// So many things are named.
    const NAMED: usize = 20;
    let is_real = !told.reaches.is_empty();
    let root = name(&place.root);
    let mut lines = Vec::new();
    if is_real {
        lines.push(
            "These tests make real things with your credentials, and run what their code runs on \
             this computer. They take away what they have made, unless that fails."
                .to_owned(),
        );
        lines.push("What they do besides looking at the code:".to_owned());
        lines.extend(indented(told.reaches.iter().take(NAMED)));
        let more = told.reaches.len().saturating_sub(NAMED);
        lines.extend((more > 0).then(|| format!("  and {more} more")));
    } else {
        lines.push(
            "You test it, not an agent. Every provider is mocked, and is started all the same to \
             ask it what it knows, without your credentials."
                .to_owned(),
        );
    }
    lines.extend(told.carried.as_ref().map(carries));
    lines.extend(judged.words());
    let title = match is_real {
        true => format!("Run the tests of {root} with real providers?"),
        false => format!("Start the providers of {root}?"),
    };
    Question {
        title,
        scope: scope(judged, place),
        lines,
        typed: (is_real && told.is_production).then(|| place.name().to_owned()),
        moves: None,
        button: "Run Tests",
        is_production: told.is_production,
        is_destructive: is_real,
    }
}
