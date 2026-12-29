//! What is done to a process, in a real window over a made-up computer. The
//! one real process here is a child that its test started.

use std::path::{Path, PathBuf};

use ghostty_config::Action;
use gpui::{Context as Within, VisualTestContext, Window, WindowHandle};
use overterm_activity::list::Fold;
use overterm_activity::made::Done;
use overterm_activity::process::User;
use overterm_activity::signal::Signal;
use overterm_terminal::TerminalSettings;
use overterm_window::commands::SplitRight;
use overterm_window::{Entry, Host, Item, Panel, Runs, Says, Takes, Word};

use super::*;
use crate::{ACTIVITY, Activity};

pub(super) const OPENS: &str =
    if cfg!(target_os = "macos") { "alt-cmd-a" } else { "ctrl-shift-x a" };

struct Scripted {
    reads: Reads,
    page: RefCell<Option<Entity<ActivityPage>>>,
    rested: Rested,
    info: Asked,
    briefs: Briefs,
}

/// What an agent was to be told.
type Briefs = Rc<RefCell<Vec<overterm_agents::brief::Brief>>>;

/// Tabs whose Tab Info was asked for.
type Asked = Rc<RefCell<Vec<overterm_layout::TabId>>>;

/// The terminals whose programs were stopped with their pane, and let go on (`false`).
type Rested = Rc<RefCell<Vec<(EntityId, bool)>>>;

impl Host for Scripted {
    fn open_with(&self, _: Takes, _: &Workspace, _: &mut gpui::App) {}

    fn terminal(
        &self,
        _: Option<PathBuf>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Result<Entity<TerminalPane>, String> {
        let settings = TerminalSettings::default();
        TerminalPane::scripted(settings, window, cx).map_err(|it| it.to_string())
    }

    fn runs(&self, _: &Entity<TerminalPane>, _: &gpui::App) -> Runs {
        Box::new(|| false)
    }

    fn ask_agent(
        &self,
        brief: overterm_agents::brief::Brief,
        _: &mut Workspace,
        _: &mut Window,
        _: &mut Within<Workspace>,
    ) {
        self.briefs.borrow_mut().push(brief);
    }

    fn tab_info(
        &self,
        tab: overterm_layout::TabId,
        cx: &mut Within<Workspace>,
    ) -> Option<gpui::AnyView> {
        self.info.borrow_mut().push(tab);
        Some(cx.new(|_| gpui::Empty).into())
    }

    fn can_suspend(&self) -> bool {
        true
    }

    fn suspend(
        &self,
        panes: Vec<Entity<TerminalPane>>,
        _: &mut gpui::App,
    ) -> gpui::Task<Result<(), String>> {
        self.rested.borrow_mut().extend(panes.iter().map(|it| (it.entity_id(), true)));
        gpui::Task::ready(Ok(()))
    }

    fn resume(&self, panes: Vec<Entity<TerminalPane>>, _: &mut gpui::App) {
        self.rested.borrow_mut().extend(panes.iter().map(|it| (it.entity_id(), false)));
    }

    fn file(&self, _: &Path, _: &mut Window, _: &mut Within<Workspace>) -> Rc<dyn Item> {
        unreachable!("no file is opened here")
    }

    fn panels(&self, window: &mut Window, cx: &mut Within<Workspace>) -> Vec<Rc<dyn Panel>> {
        let wishes =
            |_: &gpui::App| Wishes { every: Duration::from_millis(250), ..Wishes::default() };
        let activity = Activity::new(self.reads.clone(), wishes, window, cx);
        self.page.replace(Some(activity.0.clone()));
        vec![Rc::new(activity)]
    }

    fn perform(&self, _: &Action, _: &Workspace, _: &mut gpui::App) {}

    fn says_of(&self, terminal: &Entity<TerminalPane>, cx: &gpui::App) -> Says {
        Says { bar: self.reads.port_words(terminal, cx), card: None }
    }

    fn word_pressed(&self, terminal: &Entity<TerminalPane>, word: &Word, cx: &mut gpui::App) {
        self.reads.open_port(terminal, word, cx);
    }

    fn word_lines(
        &self,
        terminal: &Entity<TerminalPane>,
        word: &Word,
        cx: &gpui::App,
    ) -> Vec<Entry> {
        self.reads.port_lines(terminal, word, true, cx)
    }
}

pub(super) struct Desk {
    pub cx: VisualTestContext,
    pub window: WindowHandle<Workspace>,
    pub page: Entity<ActivityPage>,
    pub computer: Computer,
    pub hands: Made,
    pub holding: Entity<crate::Holding>,
    pub reads: Reads,
    sent: Vec<Done>,
    rested: Rested,
    pub info: Asked,
    pub briefs: Briefs,
}

/// Two tabs, “web” with a server in the foreground and “prices” with an agent;
/// a worker left behind and an app.
pub(super) fn desk(cx: &mut TestAppContext) -> Desk {
    let (computer, mut context) = computer();
    // As a shell starts them: a group each, of which one has the keyboard.
    let settle = |pid, group, front| {
        computer.update(pid, |it| {
            it.process.group = group;
            it.process.terminal_group = Some(front);
        });
    };
    for (pid, group, front) in [
        (1_100, 1_100, 1_101),
        (1_101, 1_101, 1_101),
        (1_102, 1_101, 1_101),
        (1_200, 1_200, 1_201),
        (1_201, 1_201, 1_201),
        (1_202, 1_202, 1_201),
    ] {
        settle(pid, group, front);
    }
    cx.executor().allow_parking();
    let readings = cx.update(|cx| Readings::made(cx, |wake| Sampler::made(&computer, wake)));
    let hands = Made::over(&computer, &context);
    let mut desk = desk_over(computer, readings.clone(), hands, cx);
    // The window's own tabs are the computer's two.
    for (at, tag) in ["pane-a", "pane-b"].into_iter().enumerate() {
        let new = |it: &mut Workspace, window: &mut Window, cx: &mut Within<Workspace>| {
            let id = it.new_tab(window, cx);
            (id, it.terminals().find(|it| it.0 == id).unwrap().1.entity_id())
        };
        let (id, terminal) = desk.window.update(&mut desk.cx, new).unwrap();
        desk.hands.tags.borrow_mut().insert(terminal, tag.into());
        context.tabs[at].id = TabId(id.number());
        context.panes[at].tab = TabId(id.number());
    }
    readings.read_with(&desk.cx, |it, _| it.sampler().set_context(context));
    desk.cx.simulate_keystrokes(OPENS);
    desk.until(|it| it.read(|it| !it.items().is_empty()));
    desk
}

/// A window with the page in it.
fn desk_over(
    computer: Computer,
    readings: Entity<Readings>,
    hands: Made,
    cx: &mut TestAppContext,
) -> Desk {
    let reads = cx.update(|cx| reads(readings.clone(), hands.clone(), cx));
    let (holding, same) = (reads.holding.clone(), reads.clone());
    // As the app does.
    cx.update(|cx| {
        let tells = move |holding: Entity<crate::Holding>, cx: &mut gpui::App| {
            let sampler = readings.read(cx).sampler();
            let mut context = (*sampler.context()).clone();
            holding.read(cx).fill(&mut context);
            sampler.set_context(context);
        };
        cx.observe(&holding, tells).detach();
    });
    let (rested, info, briefs) = (Rested::default(), Asked::default(), Briefs::default());
    let host = Rc::new(Scripted {
        reads,
        page: RefCell::default(),
        rested: rested.clone(),
        info: info.clone(),
        briefs: briefs.clone(),
    });
    let made = host.clone();
    let window = cx.open_window(size(px(1_300.), px(800.)), |window, cx| {
        Workspace::new(made, TerminalSettings::default(), true, window, cx)
    });
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, cx| {
        overterm_window::bind_keys(&ghostty_config::Keybinds::default(), &[&ACTIVITY], cx);
        window.activate_window();
    });
    let page = host.page.borrow().clone().unwrap();
    let reads = same;
    Desk {
        cx,
        window,
        page,
        computer,
        hands,
        holding,
        reads,
        sent: Vec::new(),
        rested,
        info,
        briefs,
    }
}

impl Desk {
    #[track_caller]
    pub fn until(&mut self, mut is_so: impl FnMut(&mut Self) -> bool) {
        let begun = std::time::Instant::now();
        while !is_so(self) {
            let said = self.said();
            if begun.elapsed().as_secs() >= 20 {
                let (told, sent) = (self.cx.pending_prompt(), self.sent());
                let asked = self.asked();
                panic!("in vain: {said:?} {asked:?} {told:?}; {} sent: {sent:?}", sent.len());
            }
            std::thread::sleep(Duration::from_millis(5));
            self.cx.run_until_parked();
        }
    }

    pub fn read<R>(&mut self, read: impl FnOnce(&ActivityPage) -> R) -> R {
        self.page.read_with(&self.cx, |it, _| read(it))
    }

    pub fn said(&mut self) -> Option<String> {
        self.read(|it| it.said.clone())
    }

    pub fn done(&mut self) -> String {
        self.read(|it| it.done.clone()).unwrap_or_default()
    }

    /// The keys, with that process chosen.
    pub fn press(&mut self, pid: u32, keys: &str) {
        self.choose(&[pid]);
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    pub fn choose(&mut self, pids: &[u32]) {
        self.page.update(&mut self.cx, |it, cx| {
            let places = it.made().unwrap().places.clone();
            let of = |pid: &u32| At::fold(Fold::Process(it.census_id(*pid)));
            let names: Vec<At> = pids.iter().map(of).collect();
            assert!(names.iter().all(|it| places.contains_key(it)), "{pids:?} aren't listed");
            let chosen = &mut it.part_mut().listing.chosen;
            chosen.clear();
            names.into_iter().for_each(|it| chosen.toggle(it));
            it.chose_another(cx);
        });
    }

    pub fn asked(&mut self) -> Option<overterm_window::Confirmation> {
        self.window.update(&mut self.cx, |it, _, cx| it.confirmation(cx).cloned()).unwrap()
    }

    /// What is asked, once it is.
    pub fn question(&mut self) -> String {
        self.until(|it| it.asked().is_some());
        self.asked().unwrap().title.to_string()
    }

    pub fn answer(&mut self, answer: &'static str) {
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
        let at = self.cx.debug_bounds(answer).unwrap_or_else(|| panic!("no {answer}")).center();
        self.cx.simulate_click(at, Modifiers::none());
        self.cx.run_until_parked();
    }

    pub fn told(&mut self) -> (String, String) {
        self.until(|it| it.cx.has_pending_prompt());
        self.cx.pending_prompt().unwrap()
    }

    /// All that was done to a process, from the first on.
    pub fn sent(&mut self) -> Vec<Done> {
        self.sent.extend(self.computer.done());
        self.sent.clone()
    }

    /// Until nothing is being done any more.
    pub fn rest(&mut self) {
        self.until(|it| !it.read(|it| it.is_acting));
    }

    pub fn written(&mut self, tag: &str) -> String {
        let id = self.hands.tags.borrow().iter().find(|it| &**it.1 == tag).map(|it| *it.0).unwrap();
        let read = |it: &mut Workspace, _: &mut Window, cx: &mut Within<Workspace>| {
            let pane = it.terminals().find(|it| it.1.entity_id() == id).unwrap().1;
            String::from_utf8(pane.read(cx).written()).unwrap()
        };
        self.window.update(&mut self.cx, read).unwrap()
    }

    pub fn tabs(&mut self) -> usize {
        self.window.update(&mut self.cx, |it, _, _| it.tabs().iter().count()).unwrap()
    }

    /// The tags of the panes that were stopped and let go on, from the first on.
    pub fn rested(&self) -> Vec<(String, bool)> {
        let tags = self.hands.tags.borrow();
        self.rested.borrow().iter().map(|(id, is)| (tags[id].to_string(), *is)).collect()
    }

    /// As a line of a process's menu does.
    pub fn wish(&mut self, wish: crate::verbs::Wish, pid: u32) {
        self.page.update_in(&mut self.cx, |it, window, cx| {
            it.act(wish, it.census_id(pid), window, cx);
        });
    }

    /// A program more, once the page knows it.
    pub fn add(&mut self, program: Program) {
        let pid = program.process.pid();
        self.computer.add(program);
        let has = |it: &ActivityPage| it.census().unwrap().rows.iter().any(|it| it.id().pid == pid);
        self.until(|it| it.read(has));
    }
}

#[gpui::test]
fn what_is_stopped_is_asked_about_and_watched(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.press(1_300, "k");
    assert!(it.question().contains("“worker” (pid 1300)"));
    // Nothing yet, and nothing after a no.
    it.answer("say no");
    it.rest();
    assert_eq!(it.sent(), []);
    it.press(1_300, "backspace");
    it.question();
    it.answer("say yes");
    it.until(|it| !it.sent().is_empty());
    assert_eq!(it.sent(), [Done::Sent(1_300, Signal::Terminate)]);
    it.rest();
    assert!(it.done().contains("worker"), "{}", it.done());
    it.computer.remove(1_300);
    let begun = it.done();
    it.until(|it| {
        it.cx.executor().advance_clock(Duration::from_millis(100));
        it.done() != begun
    });
    assert!(it.done().starts_with("Stopped"), "{}", it.done());
}

/// An app is asked as its own menu asks it, and is sent nothing.
#[gpui::test]
fn an_app_is_asked_to_quit(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    const ACME: &str = "/Applications/Acme.app/Contents/MacOS/Acme";
    it.computer.set_app(3_000, ACME);
    let sampler = it.reads.readings.read_with(&it.cx, |it, _| it.sampler().clone());
    let mut context = (*sampler.context()).clone();
    context.running_apps.insert(3_000, "/Applications/Acme.app".to_owned());
    sampler.set_context(context);
    it.add(Program::new(3_000, 1, "Acme").path(ACME));
    let id = it.read(|it| it.census_id(3_000));
    // Among the apps, which are folded.
    it.page.update(&mut it.cx, |it, cx| it.reveal(id, cx));
    it.until(|it| {
        it.read(|it| it.made().unwrap().places.contains_key(&At::fold(Fold::Process(id))))
    });
    let is_offered =
        |title| move |it: &ActivityPage| it.offers(id).iter().any(|it| it.title == title);
    assert!(it.read(is_offered("Quit…")) && !it.read(is_offered("Stop…")));
    it.press(3_000, "k");
    assert!(it.question().starts_with("Quit “Acme”"), "{}", it.question());
    it.answer("say yes");
    it.until(|it| !it.sent().is_empty());
    assert_eq!(it.sent(), [Done::AskedToQuit(3_000, false)]);
}

/// The number is another program's by the time of the yes.
#[gpui::test]
fn who_took_its_number_gets_nothing(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.press(1_300, "k");
    it.question();
    it.computer.remove(1_300);
    let mut other = Program::new(1_300, 1, "backup");
    other.process.id.start += 7_000;
    it.computer.add(other);
    it.answer("say yes");
    let (title, why) = it.told();
    assert_eq!(title, "Not sent");
    assert_eq!(why, "“worker” ended while you were asked: nothing was sent.");
    assert_eq!(it.sent(), []);
}

/// The same process, but it isn't what was asked about.
#[gpui::test]
fn what_became_another_kind_gets_nothing(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.press(1_300, "k");
    it.question();
    it.computer
        .update(1_300, |it| it.process.users = overterm_activity::process::Users::all(User::ROOT));
    it.answer("say yes");
    let (_, why) = it.told();
    assert!(why.starts_with("What “worker” is changed while you were asked"), "{why}");
    assert_eq!(it.sent(), []);
}

/// A pane's foreground job hears Ctrl-C from its own terminal, and only while
/// it has the keyboard there.
#[gpui::test]
fn a_foreground_job_is_interrupted_by_its_pane(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.press(1_101, "k");
    assert!(it.question().starts_with("Interrupt"), "{}", it.question());
    it.answer("say yes");
    it.until(|it| !it.written("pane-a").is_empty());
    assert_eq!((it.written("pane-a").as_str(), it.written("pane-b").as_str()), ("\x03", ""));
    assert_eq!(it.sent(), []);
    it.rest();
    it.press(1_101, "k");
    it.question();
    // The shell has it again.
    for pid in [1_100, 1_101, 1_102] {
        it.computer.update(pid, |it| it.process.terminal_group = Some(1_100));
    }
    it.answer("say yes");
    it.told();
    assert_eq!((it.written("pane-a").as_str(), it.sent()), ("\x03", vec![]));
}

/// What a pane was opened with goes with its pane, never by a signal.
#[gpui::test]
fn a_panes_shell_closes_the_pane(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.press(1_100, "k");
    let asked = it.question();
    assert!(asked.contains("Close"), "{asked}");
    it.answer("say yes");
    it.until(|it| it.tabs() == 1);
    assert_eq!(it.sent(), []);
}

#[gpui::test]
fn one_pane_of_a_split_is_closed_alone(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    let go = |it: &mut Workspace, window: &mut Window, cx: &mut Within<Workspace>| {
        let first = it.tabs().iter().next().unwrap().id;
        it.go_to(first, window, cx);
    };
    it.window.update(&mut it.cx, go).unwrap();
    it.cx.run_until_parked();
    it.cx.dispatch_action(SplitRight);
    it.cx.simulate_keystrokes(OPENS);
    it.until(|it| it.read(|it| !it.items().is_empty()));
    it.press(1_100, "k");
    assert!(it.question().contains("pane"), "{}", it.question());
    let panes =
        |it: &mut Desk| it.window.update(&mut it.cx, |it, _, _| it.terminals().count()).unwrap();
    assert_eq!(panes(&mut it), 3);
    it.answer("say yes");
    it.until(|it| panes(it) == 2);
    assert_eq!(it.tabs(), 2);
}

/// Force Quit is preceded by the milder thing, once.
#[gpui::test]
fn a_force_quit_offers_to_stop_it_first(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.press(1_300, "shift-k");
    let (title, _) = it.told();
    assert!(title.ends_with("Stop it first?"), "{title}");
    it.cx.simulate_prompt_answer("Stop");
    it.question();
    it.answer("say yes");
    it.until(|it| !it.sent().is_empty());
    it.rest();
    // It was asked a moment ago.
    it.press(1_300, "shift-k");
    assert!(it.question().starts_with("Force"), "{}", it.question());
    assert!(!it.cx.has_pending_prompt());
    it.answer("say yes");
    it.until(|it| it.sent().len() == 2);
    let both = [Done::Sent(1_300, Signal::Terminate), Done::Sent(1_300, Signal::Kill)];
    assert_eq!(it.sent(), both);
}

#[gpui::test]
fn what_is_suspended_here_is_resumed_here(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.press(1_300, "p");
    it.until(|it| it.done().starts_with("Suspended") || it.asked().is_some());
    if it.asked().is_some() {
        it.answer("say yes");
    }
    it.until(|it| it.done().starts_with("Suspended"));
    it.rest();
    assert_eq!(it.sent(), [Done::Sent(1_300, Signal::Stop)]);
    it.computer.update(1_300, |it| *it = it.clone().stopped());
    // Its key is the other one now, by what the page itself knows.
    let resumes = |it: &ActivityPage| {
        let id = it.census_id(1_300);
        it.offers(id).iter().any(|it| it.title == "Resume" && it.why.is_none())
    };
    it.until(|it| it.read(resumes));
    it.press(1_300, "p");
    it.until(|it| it.done().starts_with("Resumed") || it.asked().is_some());
    if it.asked().is_some() {
        it.answer("say yes");
    }
    it.until(|it| it.done().starts_with("Resumed"));
    assert_eq!(it.sent()[1..], [Done::Sent(1_300, Signal::Continue)]);
}

/// With one question, and each of them read again after it.
#[gpui::test]
fn several_are_stopped_with_one_question(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.computer.add(Program::new(1_301, 1, "sync").tag("pane-b"));
    it.until(|it| it.read(|it| it.census().unwrap().rows.iter().any(|it| it.id().pid == 1_301)));
    it.until(|it| {
        it.read(|it| {
            let id = it.census_id(1_301);
            let name = At::fold(overterm_activity::list::Fold::Process(id));
            it.made().is_some_and(|it| it.places.contains_key(&name))
        })
    });
    it.choose(&[1_300, 1_301]);
    it.cx.simulate_keystrokes("k");
    it.question();
    it.computer.remove(1_301);
    it.answer("say yes");
    it.told();
    assert_eq!(it.sent(), [Done::Sent(1_300, Signal::Terminate)]);
    it.cx.simulate_prompt_answer("OK");
    it.rest();
    // Those that act on one say so.
    it.choose(&[1_300, 1_102]);
    it.cx.simulate_keystrokes("x");
    assert_eq!(it.said().as_deref(), Some(crate::keys::ONE_ROW));
}

/// One list for the menu, the buttons and the keys; the menu is asked for by `m`,
/// and a key that asks which has its part alone.
#[gpui::test]
fn everything_is_offered_in_one_order(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    let id = it.read(|it| it.census_id(1_300));
    let titles: Vec<String> =
        it.read(|it| it.offers(id).iter().map(|it| it.title.clone()).collect());
    let expected = [
        "Interrupt…",
        "Stop…",
        "Force Quit…",
        "Send a Signal",
        "Stop Its Tree…",
        "Stop Its Group…",
        "Stop Its Parent…",
        "Suspend",
        "Run in Background",
        "Lower Priority",
    ];
    assert_eq!(titles, expected);
    // A key for each that has one, and it is a key of the page's.
    let has_key =
        |it: &crate::verbs::Offer| it.key.is_none_or(|key| KEYS.iter().any(|it| it.sign == key));
    assert!(it.read(|it| it.offers(id).iter().all(has_key)));
    // What can't be done says why, and what can says nothing.
    let of = |it: &ActivityPage, title: &str| {
        let offer = it.offers(id).into_iter().find(|it| it.title == title).unwrap();
        offer.why
    };
    assert!(it.read(|it| of(it, "Interrupt…")).is_some());
    assert_eq!(it.read(|it| of(it, "Stop…")), None);
    // An agent is stopped as one.
    let agent = it.read(|it| it.census_id(1_201));
    let first: Vec<_> = it.read(|it| {
        it.offers(agent).iter().filter(|it| it.is_button).map(|it| it.title.clone()).collect()
    });
    assert_eq!(first, ["Interrupt Turn…", "Stop Agent…"]);
}

/// The nice goes up by the step that was chosen, after a yes.
#[gpui::test]
fn a_priority_is_lowered(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    let id = it.read(|it| it.census_id(1_300));
    it.page.update_in(&mut it.cx, |it, window, cx| {
        it.act(crate::verbs::Wish::Lower(crate::verbs::Step::Five), id, window, cx);
    });
    it.question();
    it.answer("say yes");
    it.until(|it| !it.sent().is_empty());
    let nice = overterm_activity::signal::Priority::Nice(5);
    assert_eq!(it.sent(), [Done::Prioritized(1_300, nice)]);
    it.until(|it| it.done().ends_with("runs at nice 5"));
}

/// Under what listens, whether anything listens in them or not.
#[gpui::test]
fn reserved_ports_are_named_under_what_listens(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    let at = |it: &mut Desk| {
        it.cx.update(|window, _| window.refresh());
        it.cx.run_until_parked();
        it.cx.debug_bounds("the port blocks").is_some()
    };
    it.cx.simulate_keystrokes("2");
    assert!(!at(&mut it), "New Task reserved none");
    let said = "Port blocks reserved by New Task: 42000–42009 feat/cart.";
    it.hands.reserved.replace(Some(said.into()));
    assert!(at(&mut it));
    it.cx.simulate_keystrokes("1");
    assert!(!at(&mut it));
}

/// The disk's room is among the computer's figures, and leads to its page.
#[gpui::test]
fn the_room_on_the_disk_leads_to_its_page(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    let at = |it: &mut Desk| {
        it.cx.update(|window, _| window.refresh());
        it.cx.run_until_parked();
        it.cx.debug_bounds("the room on the disk")
    };
    assert_eq!(at(&mut it), None, "nobody looks after the disks");
    let said = "40 GB of 994 GB".to_owned();
    it.hands.room.replace(Some(crate::Room { said, is_low: true }));
    let line = at(&mut it).unwrap().center();
    it.cx.simulate_click(line, Modifiers::none());
    it.cx.run_until_parked();
    assert_eq!(it.hands.led_to_disk.get(), 1);
    it.cx.simulate_keystrokes("4");
    assert_eq!(it.hands.led_to_disk.get(), 2);
}

/// Beside its tab, in the default browser, or as a request.
#[gpui::test]
fn a_ports_address_is_opened(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.cx.simulate_keystrokes("2");
    it.until(|it| it.read(|it| it.made().is_some()));
    // The worker's, whose tab is known by what is read.
    it.cx.simulate_keystrokes("down down");
    let (url, tab) = it.read(|it| {
        let port = it.closer.as_ref().unwrap().site().unwrap();
        (port.url.clone().unwrap(), port.tab)
    });
    assert!(url.ends_with(":8080") && tab.is_some(), "{url} {tab:?}");
    let opened = it.hands.opened.clone();
    it.cx.simulate_keystrokes("alt-o");
    assert_eq!(it.cx.opened_url().as_deref(), Some(&*url));
    assert_eq!(*opened.borrow(), [], "whatever is set");
    it.cx.simulate_keystrokes("o");
    assert_eq!(*opened.borrow(), [(url.clone(), tab)]);
    it.cx.simulate_keystrokes("m");
    let menu = it.window.update(&mut it.cx, |it, _, cx| it.menu_labels(cx)).unwrap().unwrap();
    assert!(menu.iter().any(|it| it.starts_with("Open in Browser")), "{menu:?}");
    assert!(menu.iter().any(|it| it.starts_with("Open in Default Browser")), "{menu:?}");
    let is_one = |it: &&String| *it != "-" && !it.starts_with('(');
    let request = |it: &String| it == "New API Request to :8080";
    let at = menu.iter().filter(is_one).position(request).unwrap_or_else(|| panic!("{menu:?}"));
    (0..=at).for_each(|_| it.cx.simulate_keystrokes("down"));
    it.cx.simulate_keystrokes("enter");
    it.cx.run_until_parked();
    assert_eq!(*it.hands.requests.borrow(), [(url, tab)]);
}

#[gpui::test]
fn a_port_is_freed_by_its_holder(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.cx.simulate_keystrokes("f");
    assert_eq!(it.said().as_deref(), Some("f frees a port: select it in Listening (2)"));
    it.cx.simulate_keystrokes("2");
    it.until(|it| it.read(|it| it.made().is_some()));
    // :5173 first, then the worker's.
    it.cx.simulate_keystrokes("down down f");
    let asked = it.question();
    let lines = it.asked().unwrap().lines;
    assert!(lines.iter().any(|it| it.contains("8080")), "{asked} {lines:?}");
    it.answer("say yes");
    it.until(|it| !it.sent().is_empty());
    assert_eq!(it.sent(), [Done::Sent(1_300, Signal::Terminate)]);
    it.rest();
    it.computer.remove(1_300);
    let begun = it.done();
    it.until(|it| {
        it.cx.executor().advance_clock(Duration::from_millis(100));
        it.done() != begun
    });
    assert!(it.done().contains(":8080"), "{}", it.done());
}

/// What isn't the person's to change says so, and nothing is asked.
#[gpui::test]
fn what_cant_be_done_says_why(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    for (pid, keys) in [(1_000, "k"), (200, "k"), (200, "shift-k"), (200, "p")] {
        // It is in a group that is folded.
        it.page.update(&mut it.cx, |it, cx| it.reveal(it.census_id(pid), cx));
        it.until(|it| it.read(|it| it.chosen().iter().map(|it| it.pid).eq([pid])));
        it.cx.simulate_keystrokes(keys);
        it.until(|it| it.said().is_some());
        it.rest();
        let said = it.said().unwrap();
        assert!(said.starts_with("Overterm doesn’t do that to"), "{pid} {keys}: {said}");
        assert!(it.asked().is_none());
    }
    it.cx.simulate_keystrokes("x");
    assert!(it.said().is_some());
    assert_eq!(it.sent(), []);
}

/// From the page to the tab, which is in the very window that has the page.
#[gpui::test]
fn a_process_leads_to_its_tab(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    let front = |it: &mut Desk| {
        it.window.update(&mut it.cx, |it, _, _| it.tabs().selected_id().unwrap().number()).unwrap()
    };
    let last = front(&mut it);
    it.press(1_102, "g");
    assert_eq!(it.said(), None);
    assert_ne!(front(&mut it), last);
}

/// Whoever is asked for a yes hears about a change of terraform's, and it is
/// interrupted, never ended.
#[gpui::test]
fn a_change_of_terraforms_is_interrupted(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    let apply = Program::new(1_103, 1_100, "terraform").on(3).words("terraform apply");
    it.computer.add(apply.while_in_foreground(1_101));
    let is_there = |it: &ActivityPage| {
        let rows = &it.census().unwrap().rows;
        let Some(id) = rows.iter().map(|it| it.id()).find(|it| it.pid == 1_103) else {
            return false;
        };
        let name = At::fold(overterm_activity::list::Fold::Process(id));
        it.made().is_some_and(|it| it.places.contains_key(&name))
    };
    it.until(|it| it.read(is_there));
    it.press(1_103, "k");
    assert!(it.question().starts_with("Interrupt"), "{}", it.question());
    it.answer("say yes");
    it.until(|it| !it.sent().is_empty());
    let is_interrupt = |it: &Done| {
        matches!(
            it,
            Done::Sent(1_103, Signal::Interrupt) | Done::SentToGroup(1_103, Signal::Interrupt)
        )
    };
    assert!(it.sent().iter().all(is_interrupt), "{:?}", it.sent());
    it.rest();
    it.press(1_103, "shift-k");
    it.until(|it| it.said().is_some());
    assert!(it.said().unwrap().starts_with("Overterm doesn’t do that to"));
}

/// Not a made-up one: a program that this test started, and the page's own way
/// from the key to its end.
#[cfg(unix)]
#[gpui::test]
fn a_real_child_is_stopped(cx: &mut TestAppContext) {
    use std::os::unix::process::CommandExt as _;
    use std::os::unix::process::ExitStatusExt as _;

    struct Ended(std::process::Child);
    impl Drop for Ended {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let sleep = std::process::Command::new("sleep").arg("120").process_group(0).spawn().unwrap();
    let mut child = Ended(sleep);
    let program = overterm_platform::process::ProcessId::of(child.0.id()).unwrap();
    let id = overterm_activity::system::id_of(program).unwrap();
    // It isn't this app's own: that one is none that runs.
    const NOBODY: u32 = 1_999_999;
    let signals = Signals::here(NOBODY, Started::default, true);
    assert!(signals.own(id));
    cx.executor().allow_parking();
    let readings = cx.update(Readings::new);
    readings.read_with(cx, |it, _| it.sampler().set_context(Context::new(NOBODY)));
    let mut it = desk_over(Computer::new(Os::HERE), readings, Made::of(signals), cx);
    it.cx.simulate_keystrokes(OPENS);
    it.until(|it| it.read(|it| !it.items().is_empty()));
    it.page.update(&mut it.cx, |it, cx| it.reveal(id, cx));
    it.until(|it| {
        // It was said of one that ran: what each side has of it then.
        if it.said().is_some_and(|it| it.starts_with("It has ended")) {
            let system = overterm_activity::system::here();
            let (now, listed) = (system.process(id.pid), system.processes());
            let listed = listed.map(|all| {
                let same = all.iter().filter(|it| it.process.id.pid == id.pid);
                (all.len(), same.map(|it| it.process.id).collect::<Vec<_>>())
            });
            let showed = it.read(|it| {
                let census = it.census().unwrap();
                let near = |it: &Id| it.pid == id.pid || it.start.abs_diff(id.start) < 2_000_000;
                let near: Vec<Id> = census.rows.iter().map(|it| it.id()).filter(near).collect();
                let snapshot = &census.snapshot;
                (snapshot.number, snapshot.now.clock, census.rows.len(), near)
            });
            panic!(
                "led by {id:?}; the reading (number, clock, rows, those with its pid or begun \
                 with it): {showed:?}; the child's own end: {:?}; the system has now {:?}, and \
                 lists (all, with its pid) {listed:?}; still the program it was: {}",
                child.0.try_wait(),
                now.map(|it| (it.id, it.status, it.short_name)),
                overterm_platform::process::ProcessId::of(id.pid) == Some(program),
            );
        }
        it.read(|it| it.chosen() == [id])
    });
    it.cx.simulate_keystrokes("k");
    assert!(it.question().contains("sleep"), "{}", it.question());
    assert!(child.0.try_wait().unwrap().is_none());
    it.answer("say yes");
    it.until(|_| child.0.try_wait().unwrap().is_some());
    assert_eq!(child.0.wait().unwrap().signal(), Some(15));
}
