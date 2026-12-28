use std::sync::Arc;

use jiff::tz::TimeZone;

use super::*;
use crate::agent::Agent;
use crate::context::{Pane, Tab, TabId, Title};
use crate::ended::{Ending, Finished, Parent};
use crate::list::{Group, Outside};
use crate::made::{Bullets, Computer, Program, Readings, one_pane, udp};
use crate::process::{Id, Os, Status};
use crate::snapshot::Demand;

pub(crate) const WEB: TabId = TabId(1);

/// Rows and pages of a made-up computer, one reading after the other.
pub(crate) struct Shown {
    pub computer: Computer,
    pub context: Context,
    pub known: Known,
    readings: Readings,
    pub census: Option<Census>,
}

impl Shown {
    pub fn new((computer, context): (Computer, Context)) -> Self {
        let readings = Readings::of(&computer);
        Self { computer, context, known: Known::default(), readings, census: None }
    }

    pub fn next(&mut self) -> &Census {
        let snapshot = Arc::new(self.readings.settled(&Demand::everything(), &self.context));
        self.show(snapshot)
    }

    pub fn show(&mut self, snapshot: Arc<Snapshot>) -> &Census {
        let context = Arc::new(self.context.clone());
        let known = Arc::new(self.known.clone());
        let census = Census::new(snapshot, context, known, TimeZone::UTC, self.census.as_ref());
        self.census.insert(census)
    }

    pub fn page(&mut self, view: &View) -> Page {
        if self.census.is_none() {
            self.next();
        }
        Page::new(self.census.as_ref().unwrap(), view, &Beside::default())
    }
}

/// The computer that the filters' cases are about.
pub(crate) fn small() -> (Computer, Context) {
    let (computer, context) = one_pane(Os::Mac);
    computer.add(Program::new(1, 0, "launchd").root());
    let words = "node acme-vite.js --port 5173 --password fake-secret-7";
    let server = Program::new(1_102, 1_101, "node").words(words).on(3).group(1_102);
    computer.add(server.listens("127.0.0.1", 5_173));
    let worker = Program::new(1_103, 1_102, "python3").words("python3 -m acme_worker");
    computer.add(worker.on(3).group(1_102));
    let mut job = Program::new(1_104, 1_101, "acme-job").on(3).group(1_104);
    job.process.status = Status::Stopped;
    computer.add(job);
    let agent = Program::new(2_000, 1, "globex-agent").memory(2 << 30);
    computer.add(agent.listens("0.0.0.0", 8_080).socket(udp("0.0.0.0", 5_353)));
    computer.add(Program::new(300, 1, "fakeservd").root().path("/usr/libexec/fakeservd"));
    for pid in [1_101, 1_102, 1_103] {
        computer.update(pid, |program| program.usage.as_mut().unwrap().threads = 3);
    }
    (computer, context)
}

fn filtered(filter: &str) -> View {
    View { filter: filter.to_owned(), ..View::default() }
}

fn lines(items: &[Item]) -> Vec<(&str, usize)> {
    items
        .iter()
        .filter_map(|item| match item {
            Item::Process(line) => Some((line.row.name(), line.depth)),
            _ => None,
        })
        .collect()
}

fn groups(items: &[Item]) -> Vec<&Group> {
    items
        .iter()
        .filter_map(|item| match item {
            Item::Group(group) => Some(group),
            _ => None,
        })
        .collect()
}

fn titles(items: &[Item]) -> Vec<&str> {
    groups(items).into_iter().map(|group| group.title.as_str()).collect()
}

#[test]
fn a_page_counts_what_there_is() {
    let mut shown = Shown::new(small());
    let page = shown.page(&View::default());
    let summary = &page.summary;
    assert_eq!((summary.processes, summary.own, summary.shown), (9, 6, 9));
    assert_eq!((summary.matched, summary.listening, summary.exposed), (9, 3, 2));
    assert!(!summary.has_rates && summary.busiest.is_empty());
    assert_eq!(summary.stopped, [crate::process::Id { start: 1_104_000, pid: 1_104 }]);
    let ports: Vec<u16> = page.ports.iter().map(|row| row.port).collect();
    assert_eq!(ports, [5_173, 5_353, 8_080]);

    let server = &page.ports[0];
    assert_eq!(server.url.as_deref(), Some("http://127.0.0.1:5173"));
    let words = ":5173 tcp, node, pid 1102, This computer, in “web”";
    assert_eq!(server.spoken(), words);
    let row = page.rows.iter().find(|row| row.id().pid == 1_102).unwrap();
    assert_eq!(row.spoken(), "node, pid 1102, in “web”");
    assert_eq!((row.pane, row.place.as_str()), (Some(1), "“web”"));
}

#[test]
fn the_busiest_come_first_once_there_is_a_second_reading() {
    let mut shown = Shown::new(small());
    shown.next();
    shown.computer.work(1_102, Duration::from_millis(400));
    shown.computer.work(2_000, Duration::from_millis(100));
    shown.computer.advance(Duration::from_secs(1));
    shown.census = None;
    shown.next();
    let page = shown.page(&View::default());
    assert!(page.summary.has_rates);
    let names: Vec<&str> = page.rows.iter().map(|row| row.name()).take(2).collect();
    assert_eq!(names, ["node", "globex-agent"]);
    assert_eq!(page.summary.busiest[0].name(), "node");
    assert!(page.summary.busiest.len() <= 5);
    assert!(page.rows[0].spoken().starts_with("node, pid 1102, 40.0 percent CPU, in “web”"));

    let by_name = View { sort: Sort::up(Column::Name), ..View::default() };
    assert_eq!(shown.page(&by_name).rows[0].name(), "acme-job");
}

#[test]
fn zombies_and_the_limit_are_counted() {
    let mut shown = Shown::new(small());
    let mut dead = Program::new(1_105, 1_101, "acme-dead");
    dead.process.status = Status::Zombie;
    shown.computer.add(dead);
    let mut paused = Program::new(2_001, 1, "globex-paused");
    paused.process.status = Status::Stopped;
    shown.computer.add(paused);
    let summary = shown.page(&View::default()).summary;
    assert_eq!(summary.zombies, 1);
    // One outside the tabs is nobody's business.
    assert_eq!(summary.stopped.len(), 1);
    let limited = |limit| Summary { limit: Some(limit), own: 9_100, ..summary.clone() };
    assert_eq!(limited(10_666).near_limit().as_deref(), Some("9,100 of 10,666 processes"));
    assert_eq!(limited(20_000).near_limit(), None);
    assert_eq!(limited(0).near_limit(), None);
}

#[test]
fn those_that_dont_say_who_started_them_are_counted() {
    let mut shown = Shown::new(small());
    let apples = crate::process::Signing { system: true, restricted: true };
    let hiding = |pid| Program { markers: None, ..Program::new(pid, 1, "acme-vault") };
    shown.computer.add(Program { signing: Some(apples), ..hiding(3_000) });
    assert_eq!(shown.page(&View::default()).summary.untold_words(), None);
    shown.computer.add(Program { signing: None, ..Program::new(3_001, 1, "acme-vault") });
    shown.computer.add(Program { signing: None, ..hiding(3_002) });
    shown.next();
    let summary = shown.page(&View::default()).summary;
    let one = "1 program of yours doesn’t say who started it: one that was left behind isn’t \
               listed as that.";
    assert_eq!(summary.untold_words().as_deref(), Some(one));
    let more = Summary { untold: 1_200, ..summary }.untold_words().unwrap();
    assert!(more.starts_with("1,200 programs of yours don’t say who started them: "), "{more}");
}

#[test]
fn others_are_left_out_and_counted_all_the_same() {
    let mut shown = Shown::new(small());
    let page = shown.page(&View { everyone: false, ..View::default() });
    assert!(page.rows.len() == 6 && page.rows.iter().all(|row| row.is_own));
    assert_eq!(page.summary.processes, 9);

    // A test run has its own tabs' alone.
    let page = shown.page(&View { is_isolated: true, ..View::default() });
    let mut names: Vec<&str> = page.rows.iter().map(|row| row.name()).collect();
    names.sort_unstable();
    assert_eq!(names, ["acme-job", "node", "python3", "zsh"]);
    assert_eq!(page.ports.iter().map(|row| row.port).collect::<Vec<_>>(), [5_173]);
}

#[test]
fn a_tabs_title_is_masked_wherever_it_is_said() {
    let mut shown = Shown::new(small());
    shown.context.tabs[0].title = Title::masked("psql --password hunter2 -h acme", &Bullets);
    let page = shown.page(&View::default());
    let mut said: Vec<String> = page.rows.iter().map(|row| row.spoken() + &row.place).collect();
    said.extend(page.ports.iter().map(|row| row.spoken() + &row.place + &row.owner_text));
    said.extend(titles(&page.items).into_iter().map(str::to_owned));
    assert!(said.iter().any(|text| text.contains("psql --password ")));
    let leaked: Vec<&String> = said.iter().filter(|text| text.contains("hunter2")).collect();
    assert!(leaked.is_empty(), "{leaked:?}");
}

/// A match keeps its place in the tree, and what it runs under up to its pane
/// is there with it.
#[test]
fn a_match_is_listed_under_what_it_runs_under() {
    let mut shown = Shown::new(small());
    for grouping in Grouping::ALL {
        let page = shown.page(&View { grouping, ..filtered("name:python") });
        let lines: Vec<(&str, bool)> = page
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Process(line) => Some((line.row.name(), line.is_dimmed)),
                _ => None,
            })
            .collect();
        // The login is root's, the worker's program its own.
        let above: &[&str] = match grouping {
            Grouping::User => &["zsh", "node"],
            Grouping::App => &[],
            _ => &["login", "zsh", "node"],
        };
        let mut expected: Vec<(&str, bool)> = above.iter().map(|name| (*name, true)).collect();
        expected.push(("python3", false));
        assert_eq!(lines, expected, "{grouping:?}");
        assert_eq!(page.summary.matched, 1);
    }
    let flat = shown.page(&View { is_tree: false, ..filtered("python") });
    assert_eq!(flat.rows.iter().map(|row| row.name()).collect::<Vec<_>>(), ["python3"]);
}

#[test]
fn each_list_has_a_filter_of_its_own() {
    let mut shown = Shown::new(small());
    let all = shown.page(&View::default());
    let page = shown.page(&filtered("name:python"));
    assert_eq!((&page.ports, &page.listeners), (&all.ports, &all.listeners));
    assert_eq!(page.summary.listening, all.summary.listening);
    let page = shown.page(&View { port_filter: "proto:udp".into(), ..View::default() });
    assert_eq!(page.ports.iter().map(|row| row.port).collect::<Vec<_>>(), [5_353]);
    assert_eq!((page.listeners, page.rows), (all.listeners, all.rows));
}

#[test]
fn a_group_that_comes_folded_opens_on_a_match() {
    let mut shown = Shown::new(small());
    let has = |page: &Page| lines(&page.items).iter().any(|(name, _)| *name == "fakeservd");
    assert!(!has(&shown.page(&View::default())));
    let found = shown.page(&filtered("name:fakeservd"));
    assert!(has(&found));
    // The person's own fold stays.
    let key = groups(&found.items)[0].key.clone();
    let folds = [(key.clone(), true)].into();
    assert!(!has(&shown.page(&View { folds, ..filtered("name:fakeservd") })));
    let folds = [(key, false)].into();
    assert!(has(&shown.page(&View { folds, ..View::default() })));
}

/// Two checkouts of a repository, an agent with what it runs, a tab of two
/// panes, and what left its terminal.
fn busy() -> (Computer, Context) {
    let (computer, mut context) = one_pane(Os::Mac);
    let shop = |id, title: &str, checkout: Option<&str>, branch: Option<&str>| Tab {
        checkout: checkout.map(str::to_owned),
        branch: branch.map(str::to_owned),
        ..Tab::new(id, Title::masked(title, &Bullets))
    };
    context.tabs = vec![
        shop(TabId(3), "notes", None, None),
        shop(WEB, "web", Some("/work/shop"), Some("main")),
        shop(TabId(2), "agent", Some("/work/shop-api"), Some("api")),
        shop(TabId(4), "second", Some("/work/shop"), Some("main")),
    ];
    context.checkouts = vec!["/work/shop".into(), "/work/shop-api".into()];
    for (tag, tab, login) in
        [("pane-b", TabId(2), 1_200), ("pane-c", TabId(3), 1_300), ("pane-d", WEB, 1_400)]
    {
        let terminal = u64::from(login);
        let root = computer.add(Program::new(login, 1_000, "login").root().on(terminal));
        computer.add(Program::new(login + 1, login, "zsh").on(terminal));
        let tag = tag.into();
        context.panes.push(Pane { tag, tab, root: Some(root), terminal: Some(terminal) });
    }
    let agent = |pid, parent, name: &str| Program::new(pid, parent, name).on(1_200).group(1_202);
    computer.add(agent(1_202, 1_201, "claude").words("claude"));
    computer.add(agent(1_203, 1_202, "node").words("npx mcp-server-acme"));
    computer.add(agent(1_204, 1_202, "zsh").words("/bin/zsh -c make"));
    computer.add(agent(1_205, 1_204, "make").words("make"));
    computer.add(Program::new(1_500, 1, "acme-daemon").tag("pane-a").group(1_500));
    (computer, context)
}

#[test]
fn checkouts_come_in_the_order_of_their_tabs() {
    let mut shown = Shown::new(busy());
    let page = shown.page(&View::default());
    let said = titles(&page.items);
    assert_eq!(
        &said[..10],
        [
            "shop · main",
            "“web”",
            "Pane 1",
            "Pane 2",
            "Left its terminal (1)",
            "shop-api · api",
            "“agent”",
            "Tabs outside a checkout",
            "“notes”",
            "Overterm (the app and its helpers) (1)",
        ]
    );
    let all = groups(&page.items);
    assert_eq!((all[0].count, all[0].detail.as_str()), (5, "1 tab"));
    assert_eq!(all[5].detail, "✳ Claude  1 tab");
    assert_eq!(all[6].detail, "Claude Code  1 MCP · 1 shell");
    assert_eq!(all[6].agent, Some(Agent::Claude));
    assert_eq!(all[0].memory, Some(3 * (4 << 20)));

    // The tree of the agent, and what is said of it.
    let at = page
        .items
        .iter()
        .position(|item| matches!(item, Item::Process(line) if line.row.name() == "claude"));
    let Item::Process(claude) = &page.items[at.unwrap()] else { unreachable!() };
    assert_eq!((claude.depth, claude.under.as_str()), (4, "1 MCP · 1 shell"));
    let tree = lines(&page.items);
    let below: Vec<_> = tree.iter().skip_while(|(name, _)| *name != "claude").take(4).collect();
    assert_eq!(below, [&("claude", 4), &("node", 5), &("zsh", 5), &("make", 6)]);
}

#[test]
fn a_folded_process_hides_what_it_runs() {
    let mut shown = Shown::new(busy());
    let claude = shown.next().rows.iter().find(|row| row.name() == "claude").unwrap().id();
    let folds = [(Fold::Process(claude), true)].into();
    let page = shown.page(&View { folds, ..View::default() });
    assert!(!lines(&page.items).iter().any(|(name, _)| *name == "make"));
    let line = page.items.iter().find_map(|item| match item {
        Item::Process(line) if line.row.id() == claude => Some(line),
        _ => None,
    });
    assert!(line.is_some_and(|line| line.is_folded && line.has_children));

    // Folding a group hides it too, unless a link leads into it.
    let folds: Folds = [(Fold::Tab(TabId(2)), true)].into();
    let page = shown.page(&View { folds: folds.clone(), ..View::default() });
    assert!(!lines(&page.items).iter().any(|(name, _)| *name == "claude"));
    let page = shown.page(&View { folds, reveal: Some(claude), ..View::default() });
    assert!(lines(&page.items).iter().any(|(name, _)| *name == "claude"));
}

#[test]
fn a_long_group_is_cut_and_says_how_many_are_left() {
    let mut shown = Shown::new(small());
    for pid in 3_000..3_020 {
        shown.computer.add(Program::new(pid, 1, "globex-many"));
    }
    let view = View { grouping: Grouping::None, most: 6, ..View::default() };
    let page = shown.page(&view);
    assert_eq!(lines(&page.items).len(), 6);
    let Some(Item::More { key, count, .. }) = page.items.last() else { panic!("it is cut") };
    assert_eq!(*count, 23);
    let folds = [(key.clone(), false)].into();
    let page = shown.page(&View { folds, ..view.clone() });
    assert_eq!(lines(&page.items).len(), 29);

    // What a fold hides isn't more.
    let launchd = shown.next().rows.iter().find(|row| row.id().pid == 1).unwrap().id();
    let folds = [(Fold::Process(launchd), true)].into();
    let page = shown.page(&View { folds, ..view });
    assert_eq!(page.items.len(), 1);
}

#[test]
fn the_other_groupings_say_whose_and_how_many() {
    let mut shown = Shown::new(busy());
    let said = |shown: &mut Shown, grouping| {
        let page = shown.page(&View { grouping, ..View::default() });
        titles(&page.items).into_iter().map(str::to_owned).collect::<Vec<_>>()
    };
    let tabs = said(&mut shown, Grouping::Tab);
    assert_eq!(tabs[..3], ["“notes”", "“web”", "Pane 1"]);
    assert!(tabs.contains(&"Left its terminal (1)".to_owned()));
    let agents = said(&mut shown, Grouping::Agent);
    assert_eq!(agents, ["Claude · “agent” · shop-api", "No agent"]);
    let users = said(&mut shown, Grouping::User);
    assert_eq!(users, ["Yours (user 501)", "root"]);
    let apps = said(&mut shown, Grouping::App);
    assert!(apps.contains(&"zsh ×5".to_owned()) && apps.contains(&"Overterm".to_owned()));
    assert!(said(&mut shown, Grouping::None).is_empty());
}

#[test]
fn a_scope_has_its_tabs_and_no_more() {
    let mut shown = Shown::new(busy());
    let mut pids = |scope| {
        let page = shown.page(&View { scope, ..View::default() });
        let mut pids: Vec<u32> = page.rows.iter().map(|row| row.id().pid).collect();
        pids.sort_unstable();
        pids
    };
    assert_eq!(pids(Scope::Tab(TabId(3))), [1_300, 1_301]);
    let shop = Scope::Checkout("/work/shop".into());
    assert_eq!(pids(shop.clone()), [1_100, 1_101, 1_400, 1_401, 1_500]);
    let tabs = pids(Scope::AllTabs);
    assert!(tabs.contains(&1_000) && !tabs.contains(&1));
    assert!(pids(Scope::Computer).contains(&1));

    let tab = Scope::Tab(WEB);
    assert_eq!(tab.wider(Some("/work/shop")), Some(shop.clone()));
    assert_eq!(tab.wider(None), Some(Scope::AllTabs));
    assert_eq!(shop.narrower(Some("/work/shop"), Some(WEB)), Some(tab.clone()));
    assert_eq!(Scope::AllTabs.narrower(None, Some(WEB)), Some(tab));
    assert_eq!(Scope::Computer.wider(None), None);
}

#[test]
fn containers_are_listed_under_their_checkout() {
    let mut shown = Shown::new(busy());
    let container = |name: &str, folder: &str| Container {
        id: name.to_owned(),
        name: name.to_owned(),
        project: Some("shop".into()),
        folder: Some(folder.to_owned()),
        cpu: Some(1.5),
        memory: Some(1 << 20),
    };
    let containers = vec![container("redis", "/work/shop/deploy"), container("db", "/work/shop")];
    let beside = Beside { containers, ..Beside::default() };
    shown.next();
    let census = shown.census.as_ref().unwrap();
    let page = Page::new(census, &View::default(), &beside);
    let all = groups(&page.items);
    let stack = all.iter().find(|group| matches!(group.key, Fold::Containers(_))).unwrap();
    assert_eq!(stack.title, "In containers: db, redis");
    assert_eq!(stack.detail, "compose project shop");
    assert_eq!((stack.count, stack.cpu, stack.memory), (0, Some(3.0), Some(2 << 20)));
    assert_eq!(all[0].memory, Some(3 * (4 << 20) + (2 << 20)));
    let names: Vec<&str> = page
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Container(container) => Some(container.name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(names, ["db", "redis"]);

    // Not in a tab's own list, and not in a filtered one.
    for view in [View { scope: Scope::Tab(WEB), ..View::default() }, filtered("zsh")] {
        let page = Page::new(census, &view, &beside);
        assert!(!page.items.iter().any(|item| matches!(item, Item::Container(_))));
    }
}

#[test]
fn a_new_process_is_marked_and_an_ended_one_shown_once_more() {
    let mut shown = Shown::new(small());
    assert!(shown.next().rows.iter().all(|row| row.new_since.is_none()));
    shown.computer.advance(Duration::from_secs(3_600));
    shown.next();
    let mut late = Program::new(1_110, 1_101, "acme-late");
    late.process.id.start = 3_600_000_000 + 5_000_000;
    shown.computer.add(late);
    shown.computer.remove(1_103);
    shown.computer.advance(Duration::from_secs(2));
    let census = shown.next();
    let is_new = |census: &Census, pid| {
        census.rows.iter().any(|row| row.id().pid == pid && row.new_since.is_some())
    };
    assert_eq!(census.gone.iter().map(|row| row.name()).collect::<Vec<_>>(), ["python3"]);
    let page = shown.page(&View::default());
    let gone = page.rows.iter().find(|row| row.is_ended).unwrap();
    assert_eq!(gone.spoken(), "python3, pid 1103, in “web”, ended");
    assert_eq!(gone.cpu(), None);
    // It counts for nothing.
    assert_eq!(page.summary.shown, page.summary.processes);

    // The same reading again keeps it, the next has it no more.
    let same = shown.census.as_ref().unwrap().snapshot.clone();
    assert_eq!(shown.show(same).gone.len(), 1);
    shown.computer.advance(Duration::from_secs(1));
    assert!(shown.next().gone.is_empty());
    assert!(!is_new(shown.census.as_ref().unwrap(), 1_102));
}

/// The rows are oldest first, which is by number only until the numbers come round.
#[test]
fn every_row_is_found_once_the_numbers_have_come_round() {
    let mut shown = Shown::new(small());
    for (at, pid) in [90_000, 99_998, 150, 151, 40, 700].into_iter().enumerate() {
        let mut late = Program::new(pid, 1, "acme-late");
        late.process.id.start = 3_600_000_000 + at as u64;
        shown.computer.add(late);
    }
    shown.computer.advance(Duration::from_secs(3_700));
    let census = shown.next();
    for row in &census.rows {
        assert_eq!(census.row(row.id()).map(|it| it.id()), Some(row.id()));
    }
    let another = Id::new(150, 7);
    assert!(census.row(another).is_none());
}

#[test]
fn a_new_process_is_new_for_a_moment() {
    let mut shown = Shown::new(small());
    shown.next();
    let start = shown.census.as_ref().unwrap().snapshot.now.clock + 500_000;
    let mut late = Program::new(1_110, 1_101, "acme-late");
    late.process.id.start = start;
    shown.computer.advance(Duration::from_secs(1));
    shown.computer.add(late);
    let is_new = |shown: &mut Shown| {
        let rows = &shown.next().rows;
        rows.iter().find(|row| row.id().pid == 1_110).unwrap().new_since.is_some()
    };
    assert!(is_new(&mut shown));
    shown.computer.advance(Duration::from_secs(1));
    assert!(is_new(&mut shown));
    shown.computer.advance(Duration::from_secs(3));
    assert!(!is_new(&mut shown));
}

#[test]
fn what_ended_in_a_tab_is_remembered_with_its_most() {
    let mut shown = Shown::new(small());
    shown.next();
    shown.computer.work(1_102, Duration::from_millis(900));
    shown.computer.advance(Duration::from_secs(1));
    assert!(shown.next().ended.is_empty());
    for pid in [1_102, 2_000] {
        shown.computer.remove(pid);
    }
    shown.computer.advance(Duration::from_secs(1));
    let census = shown.next();
    // The one outside the tabs isn't.
    assert_eq!(census.ended.len(), 1);
    let ended = &census.ended[0];
    assert_eq!((&*ended.process.name, ended.process.tab), ("node", WEB));
    assert_eq!(ended.process.title.as_ref().unwrap().as_str(), "web");
    assert_eq!(ended.process.pane.as_deref(), Some("pane-a"));
    assert_eq!(ended.process.most_memory, Some(4 << 20));
    assert!(ended.process.most_cpu.is_some_and(|cpu| (89.0..91.0).contains(&cpu)));
    assert_eq!(ended.cpu.as_ref().map(Vec::len), Some(60));
    assert!(matches!(ended.process.parent, Parent::Shell | Parent::ShellInBackground));

    let at = ended.at;
    let sent = [(ended.process.id, ("SIGTERM".to_owned(), at))].into();
    let census = shown.census.as_mut().unwrap();
    census.settle(|_| None::<Vec<Finished>>, &sent);
    assert_eq!(census.ended[0].ending, Some(Ending::Sent("SIGTERM".into())));

    // Kept, once, and settled as it was.
    shown.computer.advance(Duration::from_secs(1));
    let census = shown.next();
    assert_eq!(census.ended.len(), 1);
    assert_eq!(census.ended[0].ending, Some(Ending::Sent("SIGTERM".into())));
    shown.computer.advance(Duration::from_secs(900));
    assert!(shown.next().ended.is_empty());
}

#[test]
fn what_was_left_behind_is_listed_by_checkout() {
    let mut shown = Shown::new(busy());
    let closed = |tag: &str, tab, checkout: &str| crate::context::Retired {
        tag: tag.into(),
        tab: TabId(tab),
        title: Title::masked("old", &Bullets),
        checkout: Some(checkout.to_owned()),
        agent: None,
        unknown: crate::context::Unknown::default(),
        closed: jiff::Timestamp::UNIX_EPOCH,
    };
    shown.context.retired =
        vec![closed("pane-x", 9, "/work/shop"), closed("pane-y", 8, "/work/Api")];
    shown.computer.add(Program::new(1_600, 1, "acme-left").tag("pane-x"));
    shown.computer.add(Program::new(1_601, 1, "acme-kept-on").tag("pane-x").nohup());
    shown.computer.add(Program::new(1_602, 1, "acme-other").tag("pane-y"));
    let page = shown.page(&View::default());
    let all = groups(&page.left_behind);
    let said = all.iter().map(|group| (group.title.as_str(), group.detail.as_str()));
    let said: Vec<_> = said.collect();
    assert_eq!(said, [("Api", "all certain"), ("shop", "1 certain")]);
    assert_eq!(page.summary.left_behind, 3);
    assert!(titles(&page.items).contains(&"Left Behind (3)"));

    let census = shown.census.as_ref().unwrap();
    let row = census.rows.iter().find(|row| row.id().pid == 1_601).unwrap();
    let certain: Vec<u32> = census.certain_beside(row).iter().map(|row| row.id().pid).collect();
    assert_eq!(certain, [1_600]);
    // Those of a checkout are in its scope, wherever its tabs are.
    let view = View { scope: Scope::Checkout("/work/shop".into()), ..View::default() };
    assert_eq!(Page::new(census, &view, &Beside::default()).summary.left_behind, 2);
}

/// Not in a checkout, and nobody can tell: these are two things.
#[test]
fn what_isnt_known_of_a_checkout_is_said_as_that() {
    let unknown = crate::context::Unknown { checkout: true, ..Default::default() };
    let mut shown = Shown::new(busy());
    let web = shown.context.tabs.iter_mut().find(|tab| tab.id == TabId(1)).unwrap();
    (web.checkout, web.branch, web.repository, web.unknown) = (None, None, None, unknown);
    let closed = |tag: &str, unknown| crate::context::Retired {
        tag: tag.into(),
        tab: TabId(9),
        title: Title::masked("old", &Bullets),
        checkout: None,
        agent: None,
        unknown,
        closed: jiff::Timestamp::UNIX_EPOCH,
    };
    let known = crate::context::Unknown::default();
    shown.context.retired = vec![closed("pane-x", unknown), closed("pane-y", known)];
    shown.computer.add(Program::new(1_600, 1, "acme-left").tag("pane-x"));
    shown.computer.add(Program::new(1_602, 1, "acme-other").tag("pane-y"));
    let page = shown.page(&View::default());
    let said = titles(&page.items);
    let outside = said.iter().position(|it| *it == "Tabs outside a checkout").unwrap();
    assert_eq!(said[outside + 1], "“notes”");
    let beyond = said.iter().position(|it| *it == "Tabs whose checkout isn’t known").unwrap();
    assert!(beyond > outside && said[beyond + 1] == "“web”", "{said:?}");
    assert_eq!(titles(&page.left_behind), ["Checkout not known", "Outside a checkout"]);
}

#[test]
fn a_folder_is_spelled_as_its_checkout_is() {
    let of = |folder: Option<&str>| Container {
        folder: folder.map(str::to_owned),
        ..Container::default()
    };
    let asked = std::cell::Cell::new(0);
    let real = |path: &str| {
        asked.set(asked.get() + 1);
        if path.starts_with("/var/") { format!("/private{path}") } else { path.to_owned() }
    };
    let mut containers =
        [of(Some("/private/var/shop")), of(Some("/work/a")), of(Some("/else")), of(None)];
    let checkouts = ["/work/a".to_owned(), "/var/shop".to_owned()];
    crate::list::respell(&mut containers, &checkouts, real);
    let folders: Vec<_> = containers.iter().map(|one| one.folder.as_deref()).collect();
    assert_eq!(folders, [Some("/var/shop"), Some("/work/a"), Some("/else"), None]);
    assert!(asked.get() <= 6);
}

#[test]
fn the_systems_own_group_is_named_after_it() {
    let names = [Os::Mac, Os::Linux, Os::Windows].map(|os| Outside::System.title(os));
    assert_eq!(names, ["macOS", "The kernel", "Windows"]);
}

/// Sorted by what they use, and the person has the pointer on one.
#[test]
fn a_page_is_held_in_its_order() {
    let mut shown = Shown::new(small());
    let view = View { grouping: Grouping::None, is_tree: false, ..View::default() };
    shown.next();
    let work = |shown: &mut Shown, pid| {
        shown.computer.advance(Duration::from_secs(2));
        shown.computer.work(pid, Duration::from_millis(900));
    };
    work(&mut shown, 1_102);
    shown.next();
    let first = shown.page(&view);
    let names = |page: &Page| -> Vec<String> {
        page.items.iter().filter_map(|it| Some(it.row()?.name().to_owned())).collect()
    };
    assert_eq!(names(&first)[0], "node");
    work(&mut shown, 1_103);
    shown.computer.remove(1_104);
    shown.computer.add(Program::new(1_105, 1_101, "late").on(3));
    shown.next();
    // Gone, it is said to have ended for one reading, then not at all.
    let page = shown.page(&view);
    let held = first.held(&page);
    let ended = |page: &Page, name: &str| {
        page.items.iter().filter_map(Item::row).any(|row| row.name() == name && row.is_ended)
    };
    assert!(ended(&held, "acme-job"));
    work(&mut shown, 1_103);
    shown.next();
    let page = shown.page(&view);
    let held = held.held(&page);
    assert_eq!(names(&page)[0], "python3");
    assert_eq!(names(&held), names(&first), "nothing moved, came or went");
    assert!(ended(&held, "acme-job"));
    let cpu = |page: &Page| {
        page.items.iter().filter_map(Item::row).find(|row| row.name() == "python3")?.cpu()
    };
    assert!(cpu(&held).is_some() && cpu(&held) == cpu(&page), "what it says is new");
    assert!(names(&page).contains(&"late".into()) && held.summary == page.summary);
    let places = Page::places(&held.items);
    assert_eq!(places.len(), held.items.len());
    assert!(held.items.iter().enumerate().all(|(at, it)| places[&it.name()] == at));
}

/// A reading may come before the system has said which process a pane's shell is.
#[test]
fn nothing_is_said_to_have_left_a_pane_that_isnt_known_yet() {
    let (computer, mut context) = small();
    computer.add(Program::new(1_110, 1, "worker").tag("pane-a"));
    let root = context.panes[0].root.take();
    let mut shown = Shown::new((computer, context));
    let has_left = |shown: &mut Shown| {
        shown.next();
        let page = shown.page(&View::default());
        let row = page.rows.iter().find(|row| row.id().pid == 1_110).unwrap().clone();
        let owner = row.owner.as_ref().unwrap();
        (owner.marks.left_terminal, row.is_left_behind(), row.tab)
    };
    assert_eq!(has_left(&mut shown), (false, false, Some(WEB)));
    shown.context.panes[0].root = root;
    assert_eq!(has_left(&mut shown), (true, false, Some(WEB)));
}

#[test]
fn what_is_said_beside_a_name() {
    let mut shown = Shown::new(small());
    let tagged = Program::new(1_110, 1, "left").tag("pane-a").nohup();
    shown.computer.add(tagged);
    shown.computer.update(1_103, |it| it.process.status = Status::Stopped);
    let stopped = shown.next().snapshot.table.with_pid(1_103).unwrap().id;
    shown.known.stopped.insert(stopped);
    shown.next();
    let page = shown.page(&View::default());
    let calendar = &shown.census.as_ref().unwrap().calendar;
    let chips = |pid| {
        let line = page.items.iter().find_map(|item| match item {
            Item::Process(line) if line.row.id().pid == pid => Some(line),
            _ => None,
        });
        let chips = line.unwrap().chips(Timestamp::UNIX_EPOCH, calendar);
        chips.into_iter().map(|it| it.text).collect::<Vec<_>>()
    };
    assert_eq!(chips(1_103), ["suspended here"]);
    assert!(chips(1_110).contains(&"nohup".to_owned()), "{:?}", chips(1_110));
    assert!(chips(1_102).is_empty());
}
