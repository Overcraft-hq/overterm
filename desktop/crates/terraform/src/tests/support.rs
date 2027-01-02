use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ghostty_config::Action;
use gpui::{
    AnyView, App, Context, Entity, FocusHandle, Modifiers, MouseButton, TestAppContext,
    VisualTestContext, Window, px, size,
};
use overterm_agents::brief::Brief;
use overterm_github::program::Gh;
use overterm_layout::Opening;
use overterm_platform::process::Processes;
use overterm_platform::process::warden::Guard;
use overterm_platform::{Folder, Platform};
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_terraform::marked::{Marked, Set};
use overterm_terraform::opens::Opens;
use overterm_terraform::running::Running;
use overterm_terraform_run::Runs;
use overterm_terraform_run::session::Session;
use overterm_window::{About, ChromeTheme, Front, Host, Item, Panel, Stands, Takes, Workspace};

use crate::every_page::EveryPage;
use crate::panel::RootsPanel;
use crate::plan::PlanView;
use crate::{Around, EveryRoot, Known, Plans, ROOTS, ReviewedRoots, Roots, Terraform};

const STAND_IN: &str = "overterm-terraform-stand-in";
pub const SECRET: &str = "acme-hunter2";
pub const S3: &str = "terraform {\n  backend \"s3\" {\n    bucket = \"acme-state\"\n    key = \
                      \"net.tfstate\"\n    region = \"eu-west-1\"\n  }\n}\n\nvariable \"size\" \
                      {}\n\nresource \"acme_disk\" \"a\" {\n  size = var.size\n}\n";
const LOCK: &str = "provider \"registry.terraform.io/acme/acme\" {\n  version = \"1.0.0\"\n}\n";
const STARTS: &str =
    r#"{"type":"apply_start","hook":{"resource":{"addr":"acme_disk.a"},"action":"update"}}"#;
const DONE: &str = r#"{"type":"apply_complete","hook":{"resource":{"addr":"acme_disk.a"},"action":"update","elapsed_seconds":2}}"#;
const SUMMARY: &str =
    r#"{"type":"change_summary","changes":{"add":0,"change":1,"remove":0,"operation":"apply"}}"#;

pub const APP: overterm_platform::App = overterm_platform::App {
    id: "io.github.overcraft-hq.overterm.terraform-test",
    name: "Overterm Terraform Test",
    folder: "overterm-terraform-test",
};

/// Of a disk, one that is made anew and three equal ones.
pub fn plan() -> String {
    let values =
        |size: u32| serde_json::json!({ "size": size, "key": SECRET, "tags": { "team": "acme" } });
    let change = |address: &str, kind: &str, actions: &[&str], is_new: bool| {
        let name = address.rsplit('.').next().unwrap();
        serde_json::json!({
            "address": address, "mode": "managed", "type": kind, "name": name,
            "provider_name": "registry.terraform.io/acme/acme",
            "change": {
                "actions": actions,
                "before": (!is_new).then(|| values(10)), "after": values(20),
                "before_sensitive": { "key": true }, "after_sensitive": { "key": true },
            }
        })
    };
    let mut changes = vec![
        change("acme_disk.a", "acme_disk", &["update"], false),
        change("acme_host.web", "acme_host", &["delete", "create"], false),
    ];
    for key in ["one", "two", "three"] {
        let address = format!("acme_rule.all[\"{key}\"]");
        let mut one = change(&address, "acme_rule", &["create"], true);
        one["name"] = "all".into();
        one["index"] = key.into();
        changes.push(one);
    }
    serde_json::json!({
        "format_version": "1.2", "terraform_version": "1.17.1",
        "applyable": true, "complete": true, "errored": false,
        "prior_state": { "format_version": "1.0", "terraform_version": "1.17.1" },
        "variables": { "size": { "value": 20 } },
        "configuration": { "root_module": { "resources": [{
            "address": "acme_disk.a", "mode": "managed", "type": "acme_disk", "name": "a",
            "expressions": { "size": { "references": ["var.size"] } }
        }] } },
        "resource_changes": changes,
    })
    .to_string()
}

pub fn production(root: &str) -> Marked {
    let set = Set { is_production: true, is_writable: None };
    Marked::new([(root.to_owned(), set)], "", [], [])
}

/// What was typed into a terminal: where, and what.
pub type Typed = Rc<RefCell<Vec<(PathBuf, String)>>>;

/// What was asked of the app: a file at a line, and what an agent is to be asked about.
#[derive(Clone, Default)]
pub struct Asked {
    pub opened: Rc<RefCell<Vec<(PathBuf, usize)>>>,
    pub told: Rc<RefCell<Vec<Brief>>>,
    pub led: Rc<RefCell<Vec<Opens>>>,
}

impl Around for Asked {
    fn open_at(
        &self,
        _: &mut Workspace,
        file: &Path,
        line: usize,
        _: &mut Window,
        _: &mut Context<Workspace>,
    ) {
        self.opened.borrow_mut().push((file.to_owned(), line));
    }

    fn has(&self, _: &Opens, _: &App) -> bool {
        true
    }

    fn go_to(&self, _: &mut Workspace, opens: &Opens, _: &mut Window, _: &mut Context<Workspace>) {
        self.led.borrow_mut().push(opens.clone());
    }
}

pub struct Scripted {
    pub settings: TerminalSettings,
    pub platform: Platform,
    pub app: Entity<Terraform>,
    pub typed: Typed,
    pub asked: Asked,
    pub views: Views,
    /// The gh that the review's section is to have, and that section.
    pub gh: (Gh, Processes),
    pub reviewed: Rc<RefCell<Option<ReviewedRoots>>>,
}

pub static REVIEW: About = About {
    id: "a review",
    name: "A review",
    icon: overterm_window::Icon::CHANGES,
    key: None,
    stands: Stands::Over,
    commands: &[],
};

/// The section alone, where a review has it.
struct ReviewPage(ReviewedRoots, FocusHandle);

impl Panel for ReviewPage {
    fn about(&self) -> &'static About {
        &REVIEW
    }

    fn view(&self) -> AnyView {
        self.0.view()
    }

    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.1.clone()
    }

    fn set_shown(&self, _: bool, _: &mut Window, _: &mut App) {}

    fn look_at(&self, _: &Front, _: &mut Window, _: &mut App) {}

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.apply(theme, cx);
    }
}

/// Those of the window, once it is made.
pub type Views = Rc<RefCell<Option<(Entity<RootsPanel>, Entity<PlanView>, Entity<EveryPage>)>>>;

impl Host for Scripted {
    fn open_with(&self, _: Takes, _: &Workspace, _: &mut App) {}

    fn ask_agent(
        &self,
        brief: Brief,
        _: &mut Workspace,
        _: &mut Window,
        _: &mut Context<Workspace>,
    ) {
        self.asked.told.borrow_mut().push(brief);
    }

    fn terminal(
        &self,
        _: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        TerminalPane::scripted(self.settings.clone(), window, cx).map_err(|it| it.to_string())
    }

    fn file(&self, _: &Path, _: &mut Window, _: &mut Context<Workspace>) -> Rc<dyn Item> {
        unreachable!("no file is opened here")
    }

    fn panels(&self, window: &mut Window, cx: &mut Context<Workspace>) -> Vec<Rc<dyn Panel>> {
        let plans = Plans::new(&self.app, Rc::new(self.asked.clone()), cx);
        let typed = self.typed.clone();
        let type_in = Rc::new(
            move |_: &mut Workspace, folder, line, _: &mut Window, _: &mut Context<Workspace>| {
                typed.borrow_mut().push((folder, line));
            },
        );
        let roots = Roots::new(&self.app, &plans, &self.platform, type_in, cx);
        let every = EveryRoot::new(&self.app, &roots, window, cx);
        *self.views.borrow_mut() = Some((roots.0.clone(), plans.0.clone(), every.0.clone()));
        let (gh, processes) = self.gh.clone();
        let reviewed = ReviewedRoots::new(&self.app, &roots, &self.platform, &processes, cx)
            .with_gh(gh, processes, cx);
        *self.reviewed.borrow_mut() = Some(reviewed.clone());
        let page = ReviewPage(reviewed, cx.focus_handle());
        vec![Rc::new(roots), Rc::new(plans), Rc::new(every), Rc::new(page)]
    }

    fn perform(&self, _: &Action, _: &Workspace, _: &mut App) {}
}

/// A computer of the test's own.
pub struct Desk {
    pub platform: Platform,
    pub top: PathBuf,
    pub bin: PathBuf,
    /// The terraforms that run on it, as far as anybody can tell.
    pub running: Arc<Mutex<Option<Running>>>,
    program: Option<PathBuf>,
    pub processes: Processes,
}

/// Where a build of the whole workspace puts it: above a test's own folder.
fn stand_in() -> Option<PathBuf> {
    let name = format!("{STAND_IN}{}", std::env::consts::EXE_SUFFIX);
    let test = std::env::current_exe().unwrap();
    let there = test.ancestors().skip(1).take(6).map(|it| it.join(&name)).find(|it| it.is_file());
    if there.is_none() {
        // `cargo test --workspace` builds it; this crate alone doesn't.
        eprintln!("not run: {STAND_IN} isn't built");
    }
    there
}

impl Desk {
    /// `envs/dev`, `envs/prod` and a module of both, and no terraform.
    pub fn new() -> Self {
        let platform = Platform::isolated(APP).unwrap();
        let home = platform.folders().make(Folder::Home).unwrap().canonicalize().unwrap();
        let (top, bin) = (home.join("shop"), home.join("bin"));
        fs::create_dir_all(top.join(".git")).unwrap();
        fs::create_dir_all(&bin).unwrap();
        let processes = Processes::new(Guard::Nobody).unwrap();
        let running = Arc::new(Mutex::new(Some(Running::default())));
        let desk = Self { platform, top, bin, running, program: None, processes };
        for root in ["envs/dev", "envs/prod"] {
            desk.has(
                &format!("{root}/main.tf"),
                &S3.replace("net", root.rsplit('/').next().unwrap()),
            );
            desk.has(
                &format!("{root}/net.tf"),
                "module \"net\" {\n  source = \"../../modules/net\"\n}\n",
            );
            desk.has(&format!("{root}/.terraform.lock.hcl"), LOCK);
        }
        desk.has("modules/net/main.tf", "variable \"cidr\" {\n  default = \"10.0.0.0/8\"\n}\n");
        desk
    }

    /// And one that plans and applies as it is told to. `None`: it isn't built.
    pub fn with_terraform() -> Option<Self> {
        let stand_in = stand_in()?;
        let mut desk = Self::new();
        let program = desk.bin.join(format!("terraform{}", std::env::consts::EXE_SUFFIX));
        let gh = desk.gh().program().to_owned();
        // Linux starts no program that is open for writing, and a copy may still be, in
        // a child that another test starts.
        if !(cfg!(target_os = "linux") && fs::hard_link(&stand_in, &program).is_ok()) {
            fs::copy(&stand_in, &program).unwrap();
        }
        fs::copy(&stand_in, gh).unwrap();
        // It starts the applies as well, in the place of the app.
        desk.processes = Processes::new(Guard::Program(stand_in)).unwrap();
        desk.program = Some(program);
        desk.says("plan.out", "PK\u{3}\u{4}the plan");
        desk.says("plan.exit", "2");
        desk.says("show.stdout", &plan());
        desk.says("version.stdout", r#"{"terraform_version":"1.17.1"}"#);
        desk.says("apply.stdout", &format!("{STARTS}\n{DONE}\n{SUMMARY}\n"));
        Some(desk)
    }

    pub fn has(&self, path: &str, text: &str) {
        let path = self.top.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// In the checkout, as nobody in particular.
    pub fn git(&self, asked: &[&str]) -> String {
        let home = self.platform.folders().path(Folder::Home);
        let ended = std::process::Command::new("git")
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args(asked)
            .current_dir(&self.top)
            .env("GIT_CONFIG_GLOBAL", home.join("no-config"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", home)
            .output()
            .unwrap();
        assert!(ended.status.success(), "git {asked:?}: {ended:?}");
        String::from_utf8(ended.stdout).unwrap().trim().to_owned()
    }

    /// Beside that terraform and no more than it: it does what files say. Without one there
    /// is none either.
    pub fn gh(&self) -> Gh {
        let program = self.bin.join(format!("gh{}", std::env::consts::EXE_SUFFIX));
        Gh::at(&self.processes, program, &self.platform.environment())
    }

    pub fn says(&self, file: &str, text: &str) {
        fs::write(self.bin.join(file), text).unwrap();
    }

    /// From now on a version manager is asked which terraform it is: the same one. Called
    /// before the app is there.
    pub fn is_chosen(&self) {
        fs::copy(self.program.as_ref().unwrap(), self.manager()).unwrap();
        self.says("which-terraform.stdout", self.program.as_ref().unwrap().to_str().unwrap());
    }

    fn manager(&self) -> PathBuf {
        self.bin.join(format!("mise{}", std::env::consts::EXE_SUFFIX))
    }

    pub fn known(&self, marked: Option<Marked>) -> Known {
        let manager = Some(self.manager()).filter(|it| it.is_file());
        let program = manager.or_else(|| self.program.clone());
        Known { is_on: true, marked, program, ..Known::default() }
    }

    pub fn app(&self, marked: Option<Marked>, cx: &mut App) -> Entity<Terraform> {
        let (mut environment, session) = (self.platform.environment(), Session::default());
        if self.manager().is_file() {
            // Where managers are looked for: in the test's own home, as the platform says it.
            // Windows' real paths begin in another way.
            let home = self.platform.folders().path(Folder::Home);
            environment = environment.with("PATH", home.join("bin"));
        }
        let runs = Runs::new(&self.platform, &self.processes, &environment, &session);
        let (known, running) = (self.known(marked), self.running.clone());
        let looks = Arc::new(move || running.lock().unwrap().clone());
        Terraform::new(&self.platform, &self.processes, runs, session, known, looks, cx)
    }
}

/// A window with a tab in the checkout, and the panel shown.
pub struct Stage {
    pub cx: VisualTestContext,
    pub desk: Desk,
    pub app: Entity<Terraform>,
    pub window: Entity<Workspace>,
    pub roots: Entity<RootsPanel>,
    pub plans: Entity<PlanView>,
    pub every: Entity<EveryPage>,
    pub typed: Typed,
    pub asked: Asked,
    pub reviewed: ReviewedRoots,
}

pub fn stage(cx: &mut TestAppContext, desk: Desk, marked: Option<Marked>) -> Stage {
    // The disk, its watcher and terraform answer when they do.
    cx.executor().allow_parking();
    cx.update(gpui_base::init);
    let app = cx.update(|cx| desk.app(marked, cx));
    let (settings, typed) = (TerminalSettings::default(), Typed::default());
    let (platform, views) = (desk.platform.clone(), Views::default());
    let asked = Asked::default();
    let reviewed = Rc::<RefCell<Option<ReviewedRoots>>>::default();
    let host = Rc::new(Scripted {
        asked: asked.clone(),
        settings: settings.clone(),
        platform,
        app: app.clone(),
        typed: typed.clone(),
        views: views.clone(),
        gh: (desk.gh(), desk.processes.clone()),
        reviewed: reviewed.clone(),
    });
    let opened = cx.open_window(size(px(1_300.0), px(800.0)), |window, cx| {
        Workspace::new(host, settings, true, window, cx)
    });
    let window = opened.root(cx).unwrap();
    let mut cx = VisualTestContext::from_window(*opened, cx);
    cx.update(|window, _| window.activate_window());
    let top = desk.top.clone();
    let shown = window.clone();
    cx.update(|w, cx| {
        shown.update(cx, |it, cx| {
            it.open_terminal(Some(top), Opening::Here, None, w, cx);
            // The place at the right keeps nothing: it is asked for by a plan.
            if it.shown_panel().is_none_or(|panel| panel.about().id != ROOTS.id) {
                it.show_panel(ROOTS.id, w, cx);
            }
        });
    });
    cx.run_until_parked();
    let (roots, plans, every) = views.take().unwrap();
    let reviewed = reviewed.take().unwrap();
    Stage { cx, desk, app, window, roots, plans, every, typed, asked, reviewed }
}

impl Stage {
    #[track_caller]
    pub fn until(&mut self, what: &str, mut is_so: impl FnMut(&mut Self) -> bool) {
        let from = Instant::now();
        while from.elapsed() < Duration::from_secs(30) {
            self.cx.run_until_parked();
            if is_so(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
            self.cx.executor().advance_clock(Duration::from_millis(50));
        }
        panic!("never: {what}");
    }

    pub fn roots<R>(
        &mut self,
        does: impl FnOnce(&mut RootsPanel, &mut Context<RootsPanel>) -> R,
    ) -> R {
        let roots = self.roots.clone();
        let done = self.cx.update(|_, cx| roots.update(cx, does));
        self.cx.run_until_parked();
        done
    }

    pub fn plans<R>(
        &mut self,
        does: impl FnOnce(&mut PlanView, &mut Window, &mut Context<PlanView>) -> R,
    ) -> R {
        let plans = self.plans.clone();
        let done = self.cx.update(|w, cx| plans.update(cx, |it, cx| does(it, w, cx)));
        self.cx.run_until_parked();
        done
    }

    #[track_caller]
    pub fn click(&mut self, selector: &'static str) {
        // As it is by now.
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
        let there = self.cx.debug_bounds(selector);
        let there = there.unwrap_or_else(|| panic!("{selector} isn't there"));
        self.cx.simulate_click(there.center(), Modifiers::default());
        self.cx.run_until_parked();
    }

    #[track_caller]
    pub fn right_click(&mut self, selector: &'static str) {
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
        let there = self.cx.debug_bounds(selector);
        let there = there.unwrap_or_else(|| panic!("{selector} isn't there"));
        let (at, none) = (there.center(), Modifiers::default());
        self.cx.simulate_mouse_down(at, MouseButton::Right, none);
        self.cx.simulate_mouse_up(at, MouseButton::Right, none);
        self.cx.run_until_parked();
    }

    pub fn is_drawn(&mut self, selector: &'static str) -> bool {
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
        self.cx.debug_bounds(selector).is_some()
    }

    /// Opens a root's card.
    #[track_caller]
    pub fn open(&mut self, path: &str) {
        self.until("the roots are listed", |it| {
            it.roots(|it, _| matches!(it.seen, crate::panel::Seen::Is(_)))
        });
        if self.roots(|it, _| it.open.as_deref() != Some(path)) {
            let path = path.to_owned();
            self.roots(|it, cx| it.press(&path, cx));
        }
        self.until("its card is read", |it| it.roots(|it, _| it.card.is_some()));
    }
}
