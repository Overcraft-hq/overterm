//! What a reading of this computer costs, and the lists made of it; the same
//! for 2,000 and 10,000 made-up processes, and what an hour's history holds:
//! `cargo run --release -p overterm-activity --example measure_activity`
//!
//! `… measure_activity cpu` samples for a minute and then doesn't, and says
//! what that cost. `… measure_activity compare` writes what is read of each
//! of this user's processes in columns, to be laid beside `ps`. Nothing but
//! reading.
#![allow(unsafe_code, reason = "memory is counted by the allocator, whose interface is unsafe")]

use std::alloc::{GlobalAlloc, Layout, System as Allocator};
use std::hint::black_box;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use jiff::tz::TimeZone;
use overterm_activity::context::{Context, Pane, Tab, TabId, Title};
use overterm_activity::list::Grouping;
use overterm_activity::made::{Bullets, Computer, Program, Readings};
use overterm_activity::page::{Beside, Census, Page, View};
use overterm_activity::process::Os;
use overterm_activity::sampler::Sampler;
use overterm_activity::snapshot::{Demand, Level, Snapshot};
use overterm_activity::sockets::{Kind, Protocol};
use overterm_activity::subject::Known;
use overterm_activity::system;

struct Counted;

static HELD: AtomicUsize = AtomicUsize::new(0);

// SAFETY: all is the system's own; only sizes are added up beside it.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        HELD.fetch_add(layout.size(), Ordering::Relaxed);
        // SAFETY: the caller's promise, passed on.
        unsafe { Allocator.alloc(layout) }
    }

    unsafe fn dealloc(&self, place: *mut u8, layout: Layout) {
        HELD.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: the caller's promise, passed on.
        unsafe { Allocator.dealloc(place, layout) }
    }
}

#[global_allocator]
static COUNTED: Counted = Counted;

/// With what it holds, in megabytes.
fn held<T>(make: impl FnOnce() -> T) -> (T, f64) {
    let before = HELD.load(Ordering::Relaxed);
    let made = make();
    let more = HELD.load(Ordering::Relaxed).saturating_sub(before);
    (made, more as f64 / f64::from(1 << 20))
}

/// The middle and the slowest of `times`, in milliseconds.
fn timed<T>(name: &str, times: usize, mut work: impl FnMut() -> T) {
    let mut took: Vec<f64> = (0..times)
        .map(|_| {
            let start = Instant::now();
            black_box(work());
            start.elapsed().as_secs_f64() * 1_000.0
        })
        .collect();
    took.sort_by(f64::total_cmp);
    println!("  {name:<48} {:>8.2} ms   {:>8.2} ms", took[times / 2], took[times - 1]);
}

fn lists(snapshot: &Arc<Snapshot>, context: &Arc<Context>) {
    let known = Arc::new(Known::default());
    let zone = TimeZone::system();
    let make = |before: Option<&Census>| {
        Census::new(snapshot.clone(), context.clone(), known.clone(), zone.clone(), before)
    };
    let first = make(None);
    timed("whose each is, and the rows", 11, || make(Some(&first)));
    let view = |is_tree, filter: &str| View {
        is_tree,
        grouping: Grouping::Checkout,
        filter: filter.to_owned(),
        ..View::default()
    };
    let page = |view: &View| Page::new(&first, view, &Beside::default());
    for (name, view) in [
        ("processes, ports and what was left, by checkout", view(false, "")),
        ("the same as a tree", view(true, "")),
        ("the same with a filter", view(false, "node cpu:>1")),
    ] {
        timed(name, 11, || page(&view));
    }
}

fn here(context: &Arc<Context>) {
    let start = Instant::now();
    let ((sampler, first), more) = held(|| {
        let sampler = Sampler::new(Arc::new(Bullets), || ());
        sampler.set_context((**context).clone());
        let first = sampler.census(Duration::ZERO).expect("this system lists its processes");
        (sampler, first)
    });
    let took = start.elapsed().as_secs_f64() * 1_000.0;
    println!(
        "This computer: {} processes, {} of this user's",
        first.table.len(),
        first.table.processes().iter().filter(|process| process.is_own(first.user)).count()
    );
    println!("  {:<48} {:>8}      {:>8}", "", "middle", "slowest");
    let name = "the first, with every name";
    println!("  {name:<48} {took:>8.2} ms   ({} readings, {more:.1} MB held)", first.number);
    let everything = || {
        std::thread::sleep(Duration::from_millis(300));
        let snapshot = sampler.census(Duration::ZERO).unwrap();
        snapshot.cost.time.as_secs_f64() * 1_000.0
    };
    let of = |name: &str, mut took: Vec<f64>| {
        took.sort_by(f64::total_cmp);
        let (middle, most) = (took[took.len() / 2], took[took.len() - 1]);
        println!("  {name:<48} {middle:>8.2} ms   {most:>8.2} ms");
    };
    of("everything, as every two seconds", (0..21).map(|_| everything()).collect());
    let demand = Demand::of([&Level::Panes(None)]);
    let panes = || {
        std::thread::sleep(Duration::from_millis(300));
        let snapshot = sampler.look_up(&demand, Duration::ZERO, |_| true).unwrap();
        snapshot.cost.time.as_secs_f64() * 1_000.0
    };
    of("the panes alone", (0..21).map(|_| panes()).collect());
    lists(&sampler.census(Duration::ZERO).unwrap(), context);
}

/// The process that this was started from is the pane.
fn own_pane() -> Context {
    let system = system::here();
    let me = system.process(std::process::id()).expect("this process");
    let mut context = Context::new(me.pid());
    // Started in the background, it may have none but the first process.
    let shell = system.process(me.parent).filter(|shell| shell.pid() > 1);
    let tab = TabId(1);
    context.tabs.push(Tab::new(tab, Title::masked("shell", &Bullets)));
    let root = Some(shell.map_or(me.id, |shell| shell.id));
    context.panes.push(Pane { tag: "pane".into(), tab, root, terminal: me.terminal });
    context
}

/// `count` processes, a hundred of them in ten panes, a tenth another user's.
fn made(count: u32) -> (Computer, Context) {
    let computer = Computer::new(Os::HERE);
    computer.add(Program::new(1, 0, "init").root());
    computer.add(Program::new(1_000, 1, "Overterm"));
    let mut context = Context::new(1_000);
    for tab in 0..10 {
        let (pid, terminal) = (2_000 + tab * 100, u64::from(tab) + 3);
        let shell = computer.add(Program::new(pid, 1_000, "zsh").on(terminal));
        for child in 1..10 {
            let words = format!("node server.js --port {} --password fake-secret", 3_000 + child);
            let program = Program::new(pid + child, pid + child / 2, "node").words(&words);
            let port = 20_000 + (tab * 10 + child) as u16;
            computer.add(program.on(terminal).listens("127.0.0.1", port));
        }
        let id = TabId(u64::from(tab));
        context.tabs.push(Tab::new(id, Title::masked("web", &Bullets)));
        let tag = format!("pane-{tab}").into();
        context.panes.push(Pane { tag, tab: id, root: Some(shell), terminal: Some(terminal) });
    }
    for number in 102..count {
        let pid = 10_000 + number;
        let parent = if number % 4 == 0 { 1 } else { pid - number % 4 };
        let name = format!("acme-worker-{}", number % 97);
        let program = Program::new(pid, parent, &name).words(&format!("{name} --level {number}"));
        computer.add(match number % 10 {
            0 => program.root(),
            5 => program.listens("127.0.0.1", (30_000 + number % 20_000) as u16),
            _ => program,
        });
    }
    (computer, context)
}

fn made_up(count: u32) {
    let (computer, context) = made(count);
    let context = Arc::new(context);
    println!("\n{count} made-up processes");
    println!("  {:<48} {:>8}      {:>8}", "", "middle", "slowest");
    let mut readings = Readings::of(&computer);
    while readings.everything(&context).unread > 0 {}
    let mut turn = 0;
    timed("everything, but what the system takes", 21, || {
        turn += 1;
        computer.advance(Duration::from_secs(2));
        computer.work(2_001, Duration::from_millis(turn));
        readings.everything(&context)
    });
    let snapshot = Arc::new(readings.everything(&context));
    lists(&snapshot, &context);

    // An hour, in which ten a reading end and ten begin.
    let mut next = 1_000_000;
    let mut last = Vec::new();
    for _ in 0..1_800 {
        computer.advance(Duration::from_secs(2));
        for pid in std::mem::take(&mut last) {
            computer.remove(pid);
        }
        for _ in 0..10 {
            next += 1;
            // It begins now: a start is told from its number.
            computer.add(Program::new(next, 1, "acme-job"));
            last.push(next);
        }
        computer.work(2_001, Duration::from_millis(700));
        readings.everything(&context);
    }
    let snapshot = readings.everything(&context);
    let (history, more) = held(|| (*snapshot.history).clone());
    println!(
        "  an hour's history: {more:.2} MB held for {} things, {:.2} MB by its own count",
        history.len(),
        history.bytes() as f64 / f64::from(1 << 20)
    );
}

fn cpu(context: Context) {
    let system = system::here();
    let id = system.process(std::process::id()).expect("this process").id;
    let used = || system.usage(id, None).expect("its own usage").cpu;
    let sampler = Sampler::new(Arc::new(Bullets), || ());
    sampler.set_context(context);
    let time = Duration::from_secs(60);
    let over = |name: &str| {
        let before = used();
        std::thread::sleep(time);
        let share = (used() - before) as f64 / time.as_nanos() as f64 * 100.0;
        println!("{name:<48} {share:.3} % of a core, over {} s", time.as_secs());
    };
    over("before anybody looked");
    for (name, demand) in [
        ("everything every two seconds", Demand::everything()),
        ("the panes every two seconds", Demand::of([&Level::Panes(None)])),
    ] {
        let want = sampler.want(demand, Sampler::EVERY);
        // The first names everything that runs.
        std::thread::sleep(Duration::from_secs(5));
        over(name);
        drop(want);
    }
    std::thread::sleep(Duration::from_secs(1));
    assert!(!sampler.is_running(), "its thread is gone");
    over("after everybody has gone");
}

/// Seconds, bytes and numbers, a process a line.
fn compare() {
    let sampler = Sampler::new(Arc::new(Bullets), || ());
    let snapshot = sampler.census(Duration::ZERO).expect("this system lists its processes");
    println!("pid\tparent\tstart\tcpu\tmemory\tresident\tthreads\tnice\ttcp\tudp");
    for process in snapshot.table.processes() {
        let Some(facts) = snapshot.facts.get(&process.id) else { continue };
        let (true, Some(usage)) = (process.is_own(snapshot.user), facts.usage) else { continue };
        let ports = |protocol| {
            let all = facts.sockets.iter().flat_map(|sockets| &sockets.all);
            let mut ports: Vec<String> = all
                .filter(|socket| socket.is_listener() && socket.kind == Kind::Ip(protocol))
                .map(|socket| socket.local_port.to_string())
                .collect();
            ports.sort_unstable();
            ports.dedup();
            if ports.is_empty() { "-".to_owned() } else { ports.join(",") }
        };
        println!(
            "{}\t{}\t{}\t{:.2}\t{}\t{}\t{}\t{}\t{}\t{}",
            process.pid(),
            process.parent,
            snapshot.wall_of(process.id).as_second(),
            usage.cpu as f64 / 1e9,
            usage.memory,
            usage.resident,
            usage.threads,
            process.nice,
            ports(Protocol::Tcp),
            ports(Protocol::Udp),
        );
    }
}

fn main() {
    let context = own_pane();
    match std::env::args().nth(1).as_deref() {
        Some("cpu") => cpu(context),
        Some("compare") => compare(),
        _ => {
            here(&Arc::new(context));
            made_up(2_000);
            made_up(10_000);
        }
    }
}
