use overterm_kube_rows::problem::Why;

use super::super::tests::contexts;
use super::*;

const fn at(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

/// Two that sign in in a browser, one with a program, two by themselves.
const ALL: &str = "contexts:
- {name: shop, context: {cluster: shop, user: nobody}}
- {name: payments, context: {cluster: payments, user: nobody}}
- {name: aws, context: {cluster: shop, user: aws}}
- {name: one, context: {cluster: shop, user: browser}}
- {name: two, context: {cluster: payments, user: browser}}
users:
- {name: nobody, user: {token: ghp_fake}}
- {name: aws, user: {exec: {command: aws, args: [--profile, acme]}}}
- {name: browser, user: {exec: {command: kubectl, args: [oidc-login]}}}
";

/// The same, and a Prometheus in it.
fn prometheus(context: &str) -> To {
    let prometheus = Service::of_setting("monitoring/prometheus:9090");
    To { prometheus, ..To::cluster(context) }
}

fn names(ways: Vec<To>) -> Vec<String> {
    let name = |to: To| match to.prometheus {
        Some(service) => format!("{} {service}", to.context),
        None => to.context,
    };
    ways.into_iter().map(name).collect()
}

struct World {
    rules: Rules,
    contexts: Contexts,
}

impl World {
    fn new(most: usize) -> Self {
        let contexts = contexts(ALL);
        let mut rules = Rules::new(Limits { most, idle: at(600) });
        assert!(rules.tell(&contexts).is_empty());
        Self { rules, contexts }
    }

    fn may(&mut self, name: &str, now: u64) -> Told {
        self.may_for(name, For::Page, now)
    }

    fn may_for(&mut self, name: &str, whose: For, now: u64) -> Told {
        self.may_ask(To::cluster(name), whose, now)
    }

    fn may_ask(&mut self, to: To, whose: For, now: u64) -> Told {
        self.rules.may(self.contexts.get(&to.context).unwrap(), to, whose, at(now))
    }

    /// Asks, by a way that is open then.
    fn asks(&mut self, name: &str, now: u64) -> Leave {
        self.asks_at(To::cluster(name), now)
    }

    fn asks_at(&mut self, to: To, now: u64) -> Leave {
        let told = self.may_ask(to, For::Page, now);
        let Told::Goes { leave, .. } = told else { panic!("may not: {told:?}") };
        self.rules.opened(&leave);
        self.rules.asks(&leave, at(now));
        leave
    }

    fn fails(&mut self, name: &str, problem: &Problem, now: u64) {
        let mut leave = self.asks(name, now);
        self.rules.failed(&mut leave, problem, at(now));
        self.rules.done(leave, at(now));
    }

    fn answers(&mut self, name: &str, now: u64) {
        let mut leave = self.asks(name, now);
        self.rules.answered(&mut leave, at(now));
        self.rules.done(leave, at(now));
    }

    fn is_told(&mut self, name: &str, now: u64) -> Option<Problem> {
        match self.may(name, now) {
            Told::Goes { leave, .. } => {
                self.rules.done(leave, at(now));
                None
            }
            Told::Waits => panic!("{name} waits"),
            Told::Not(problem) => Some(problem),
        }
    }

    fn stand(&self, name: &str, now: u64) -> Stand {
        self.rules.stand(name, at(now))
    }
}

#[test]
fn a_sign_in_that_failed_is_tried_again_only_by_a_press() {
    let expired = Problem::AwsSignIn { profile: Some("acme".into()) };
    let mut world = World::new(4);
    world.fails("aws", &expired, 1);
    assert_eq!(world.stand("aws", 1), Stand::Failed(expired.clone()));
    for now in [2, 40, 100_000] {
        assert_eq!(world.is_told("aws", now), Some(expired.clone()), "{now}");
    }
    for on in [Occasion::Front, Occasion::Network] {
        assert!(world.rules.retry(None, on).is_empty());
        assert_eq!(world.is_told("aws", 100_001), Some(expired.clone()), "{on:?}");
    }
    // Another's press isn't its own.
    assert!(world.rules.retry(Some("shop"), Occasion::Press).is_empty());
    assert_eq!(world.is_told("aws", 100_002), Some(expired));
    // The old program may wait for a browser yet: it is ended.
    assert_eq!(world.rules.retry(Some("aws"), Occasion::Press), ["aws"]);
    assert_eq!(world.stand("aws", 100_003), Stand::Closed);
    assert_eq!(world.is_told("aws", 100_003), None);
    // The others were never stopped.
    assert_eq!(world.is_told("shop", 2), None);
}

#[test]
fn a_cluster_that_isnt_reached_is_asked_every_half_minute_by_one() {
    let mut world = World::new(4);
    for problem in [Problem::Unreachable, Problem::NotStarted(None), Problem::NoKubectl] {
        world.fails("shop", &problem, 100);
        assert_eq!(world.is_told("shop", 101), Some(problem.clone()));
        assert_eq!(world.is_told("shop", 129), Some(problem.clone()));
        // One goes, and the others have what is known.
        let mut tries = world.asks("shop", 130);
        assert_eq!(world.is_told("shop", 130), Some(problem.clone()));
        assert_eq!(world.is_told("shop", 159), Some(problem.clone()));
        world.rules.failed(&mut tries, &problem, at(165));
        world.rules.done(tries, at(165));
        assert_eq!(world.is_told("shop", 194), Some(problem.clone()));
        // Once it answers, all go.
        let mut tries = world.asks("shop", 195);
        world.rules.answered(&mut tries, at(196));
        world.rules.done(tries, at(196));
        assert_eq!(world.is_told("shop", 196), None);
        // Another network, and it isn't waited for.
        world.fails("shop", &problem, 200);
        assert!(world.rules.retry(None, Occasion::Network).is_empty(), "its way stays open");
        assert_eq!(world.is_told("shop", 201), None);
    }
    // A connection that broke says nothing of the next.
    let broke = Problem::Broken(Some(Why::Broke));
    world.fails("shop", &broke, 300);
    assert_eq!(world.stand("shop", 300), Stand::Failed(broke));
    assert_eq!(world.is_told("shop", 300), None);
}

#[test]
fn one_browser_at_a_time() {
    let mut world = World::new(4);
    let mut first = world.asks("one", 1);
    assert!(matches!(world.may("two", 1), Told::Waits));
    assert!(matches!(world.may("one", 1), Told::Waits), "the same for its own others");
    assert_eq!(world.stand("two", 1), Stand::Behind("one".into()));
    assert_eq!(world.stand("one", 1), Stand::Open);
    assert_eq!(world.stand("shop", 1), Stand::Closed);
    assert_eq!(world.is_told("shop", 1), None, "who needs none doesn't wait");
    // None is opened for what nobody asked for.
    for whose in [For::Watch, For::Spare] {
        let told = world.may_for("two", whose, 1);
        assert!(matches!(told, Told::Not(Problem::NobodySignedIn)), "{told:?}");
    }
    world.rules.answered(&mut first, at(3));
    world.rules.done(first, at(3));
    // The first is signed in, and its watches may go; the second is next.
    let Told::Goes { leave, .. } = world.may_for("one", For::Watch, 4) else { panic!() };
    world.rules.done(leave, at(4));
    let second = world.asks("two", 4);
    // Given up: whoever comes next signs in.
    world.rules.done(second, at(5));
    let mut second = world.asks("two", 6);
    world.rules.failed(&mut second, &Problem::SignInTimedOut, at(7));
    world.rules.done(second, at(7));
    assert_eq!(world.is_told("two", 8), Some(Problem::SignInTimedOut));
    world.rules.retry(Some("two"), Occasion::Press);
    world.answers("two", 9);
    // Another's browser is nothing to one that is signed in.
    world.rules.signs_in_elsewhere("one", at(9));
    world.rules.retry(Some("one"), Occasion::Press);
    let again = world.asks("one", 9);
    assert_eq!(world.stand("two", 9), Stand::Open);
    world.rules.done(again, at(9));
    // Its way is closed for nobody used it: who signed in with it, nobody knows.
    assert_eq!(names(world.rules.idle(at(700))), ["two", "one"]);
    let told = world.may_for("one", For::Watch, 700);
    assert!(matches!(told, Told::Not(Problem::NobodySignedIn)), "{told:?}");
}

#[test]
fn a_sign_in_that_takes_long_is_said_and_goes_on() {
    let mut world = World::new(4);
    let mut first = world.asks("aws", 10);
    assert_eq!(world.stand("aws", 17), Stand::Open);
    assert_eq!(world.rules.wakes(at(10)), Some(at(18)), "to say it then");
    assert_eq!(world.stand("aws", 18), Stand::NeedsSignIn);
    assert_eq!(world.rules.wakes(at(18)), None);
    world.rules.answered(&mut first, at(30));
    world.rules.done(first, at(30));
    assert_eq!(world.stand("aws", 30), Stand::Open);
    // Signed in once, and out again while the way is open.
    let again = world.asks("aws", 40);
    assert_eq!(world.stand("aws", 47), Stand::Open);
    assert_eq!(world.stand("aws", 48), Stand::NeedsSignIn);
    // Another one was answered since: then it is the server that is slow.
    world.answers("aws", 49);
    assert_eq!(world.stand("aws", 60), Stand::Open);
    world.rules.done(again, at(61));
    // Where no program signs in, slow is slow.
    let slow = world.asks("shop", 70);
    assert_eq!(world.stand("shop", 200), Stand::Open);
    world.rules.done(slow, at(200));
    // One that was given up isn't waited for any more.
    let given_up = world.asks("aws", 210);
    world.rules.done(given_up, at(211));
    assert_eq!(world.stand("aws", 300), Stand::Open);
}

#[test]
fn who_signs_in_at_a_terminal_isnt_asked_meanwhile() {
    let mut world = World::new(4);
    let mut waits = world.asks("one", 1);
    world.rules.signs_in_elsewhere("one", at(20));
    assert!(!world.rules.is_held(&waits), "its way is to be closed");
    // What comes of the old one yet is no news.
    world.rules.answered(&mut waits, at(21));
    world.rules.failed(&mut waits, &Problem::Unreachable, at(21));
    world.rules.done(waits, at(21));
    assert_eq!(world.is_told("one", 10_000), Some(Problem::SigningIn));
    assert_eq!(world.is_told("two", 22), None, "the browser is free");
    world.rules.retry(Some("one"), Occasion::Press);
    assert_eq!(world.is_told("one", 10_001), None);
}

#[test]
fn a_context_that_is_another_now_takes_its_way_with_it() {
    let mut world = World::new(4);
    world.answers("shop", 1);
    world.fails("payments", &Problem::NeedsTerminal, 1);
    let old = world.contexts.clone();
    let asks = world.asks("aws", 1);
    // The settings are of no matter to a way.
    let same = contexts(&format!("{ALL}current-context: shop\n"));
    assert!(world.rules.tell(&same).is_empty());
    // `shop` is another cluster, `aws` is gone, `payments` has another user.
    let now = contexts(
        "clusters: [{name: shop, cluster: {server: 'https://elsewhere'}}]
contexts:
- {name: shop, context: {cluster: shop, user: nobody}}
- {name: payments, context: {cluster: payments, user: another}}
users:
- {name: nobody, user: {token: ghp_fake}}
- {name: another, user: {client-certificate: a}}
",
    );
    let mut closes = world.rules.tell(&now);
    closes.sort();
    assert_eq!(closes, ["aws", "one", "payments", "shop", "two"]);
    assert!(!world.rules.is_held(&asks));
    for name in ["shop", "payments", "aws"] {
        let told = world.rules.may(old.get(name).unwrap(), To::cluster(name), For::Page, at(2));
        assert!(matches!(told, Told::Not(Problem::Closed)), "{name}: {told:?}");
    }
    world.contexts = now;
    assert_eq!(world.is_told("shop", 2), None);
    assert_eq!(world.is_told("payments", 2), None, "the old user's problem isn't this one's");
}

#[test]
fn there_are_only_so_many_ways() {
    let mut world = World::new(2);
    let shop = world.asks("shop", 1);
    let payments = world.asks("payments", 2);
    // The page has its way, and what was open is closed for it.
    let Told::Goes { leave, closes } = world.may("aws", 3) else { panic!() };
    assert_eq!(names(closes), ["shop"]);
    assert!(!world.rules.is_held(&shop) && world.rules.is_held(&payments));
    // Whoever else asks has none; nor does it keep the browser from others.
    let told = world.may_for("one", For::Asked, 4);
    assert!(matches!(told, Told::Not(Problem::AllInUse { most: 2 })), "{told:?}");
    assert_eq!(world.stand("two", 4), Stand::Closed);
    for leave in [shop, payments, leave] {
        world.rules.done(leave, at(5));
    }
    assert_eq!(world.rules.wakes(at(5)), Some(at(605)));
    assert_eq!(names(world.rules.idle(at(604))), [""; 0]);
    assert_eq!(names(world.rules.idle(at(605))), ["payments"], "the other never opened");

    // Closed for a page, it has nobody signed in any more.
    let mut world = World::new(2);
    world.answers("one", 1);
    world.answers("shop", 2);
    let Told::Goes { leave, closes } = world.may("payments", 3) else { panic!() };
    assert_eq!(names(closes), ["one"]);
    world.rules.done(leave, at(3));
    let told = world.may_for("one", For::Watch, 4);
    assert!(matches!(told, Told::Not(Problem::NobodySignedIn)), "{told:?}");
}

#[test]
fn a_prometheus_has_a_way_of_its_own_and_counts() {
    let asked = |world: &mut World, name: &str, whose, now| {
        let told = world.may_ask(To::cluster(name), whose, now);
        let Told::Goes { leave, closes } = told else { panic!("{name} may not: {told:?}") };
        world.rules.opened(&leave);
        world.rules.done(leave, at(now));
        names(closes)
    };
    let mut world = World::new(3);
    world.answers("shop", 1);
    let charts = world.asks_at(prometheus("shop"), 2);
    // A page has its charts beside it, and one more is left for others.
    assert_eq!(asked(&mut world, "payments", For::Asked, 3), [""; 0]);
    assert_eq!(asked(&mut world, "aws", For::Asked, 4), ["payments"]);
    assert_eq!(asked(&mut world, "shop", For::Page, 5), [""; 0]);
    assert!(world.rules.is_held(&charts));
    world.rules.done(charts, at(6));
    assert_eq!(names(world.rules.idle(at(604))), ["aws"]);
    assert_eq!(names(world.rules.idle(at(605))), ["shop"]);
    assert_eq!(names(world.rules.idle(at(606))), ["shop monitoring/prometheus:9090"]);

    // Another page takes a place of theirs, and never the charts their own page's.
    let mut world = World::new(2);
    world.answers("shop", 1);
    let charts = world.asks_at(prometheus("shop"), 2);
    world.rules.done(charts, at(2));
    assert_eq!(asked(&mut world, "payments", For::Page, 3), ["shop"]);
    let left = names(world.rules.idle(at(10_000)));
    assert_eq!(left, ["shop monitoring/prometheus:9090", "payments"]);
    // Then they are nobody's, and go like any other that isn't used.
    let mut world = World::new(3);
    let charts = world.asks_at(prometheus("shop"), 1);
    world.rules.done(charts, at(1));
    world.answers("shop", 2);
    world.answers("payments", 3);
    assert_eq!(asked(&mut world, "aws", For::Asked, 4), ["shop monitoring/prometheus:9090"]);
    let mut world = World::new(1);
    world.answers("shop", 1);
    let told = world.may_ask(prometheus("shop"), For::Page, 2);
    assert!(matches!(told, Told::Not(Problem::AllInUse { most: 1 })), "{told:?}");
    assert_eq!(world.stand("shop", 2), Stand::Open);

    // Its context is another now.
    let mut world = World::new(4);
    let charts = world.asks_at(prometheus("shop"), 1);
    let now = format!("{ALL}clusters: [{{name: shop, cluster: {{server: 'https://new'}}}}]\n");
    assert!(world.rules.tell(&contexts(&now)).contains(&"shop".to_owned()));
    assert!(!world.rules.is_held(&charts));
}

#[test]
fn a_prometheus_that_isnt_reached_doesnt_stop_its_cluster() {
    let mut world = World::new(4);
    for problem in [Problem::NotStarted(None), Problem::Unreachable, Problem::Broken(None)] {
        world.answers("shop", 1);
        let mut charts = world.asks_at(prometheus("shop"), 2);
        world.rules.failed(&mut charts, &problem, at(2));
        world.rules.done(charts, at(2));
        assert_eq!(world.is_told("shop", 3), None, "{problem:?}");
        assert_eq!(world.stand("shop", 3), Stand::Open, "{problem:?}");
        let told = world.may_ask(prometheus("shop"), For::Page, 3);
        assert_eq!(matches!(told, Told::Not(_)), problem != Problem::Broken(None), "{told:?}");
        world.rules.retry(None, Occasion::Press);
    }
    // With no way to the cluster there is none to it.
    world.fails("shop", &Problem::Unreachable, 10);
    let told = world.may_ask(prometheus("shop"), For::Page, 11);
    assert!(matches!(told, Told::Not(Problem::Unreachable)), "{told:?}");
}

#[test]
fn a_sign_in_that_fails_for_one_fails_for_both() {
    let expired = Problem::AwsSignIn { profile: Some("acme".into()) };
    let mut world = World::new(4);
    world.answers("aws", 1);
    let mut charts = world.asks_at(prometheus("aws"), 2);
    world.rules.failed(&mut charts, &expired, at(2));
    world.rules.done(charts, at(2));
    assert_eq!(world.is_told("aws", 1_000), Some(expired.clone()));
    assert_eq!(world.stand("aws", 1_000), Stand::Failed(expired.clone()));
    assert_eq!(world.rules.retry(Some("aws"), Occasion::Press), ["aws"]);
    assert_eq!(world.is_told("aws", 1_001), None);
    // Its old program may wait for a browser yet: both are ended.
    let charts = world.asks_at(prometheus("aws"), 1_002);
    world.fails("aws", &expired, 1_003);
    let told = world.may_ask(prometheus("aws"), For::Page, 1_004);
    assert!(matches!(&told, Told::Not(problem) if *problem == expired), "{told:?}");
    world.rules.retry(Some("aws"), Occasion::Press);
    assert!(!world.rules.is_held(&charts));

    // Each has a program of its own that signs in, and one browser is open at a time.
    let mut first = world.asks("one", 2_000);
    assert!(matches!(world.may_ask(prometheus("one"), For::Page, 2_000), Told::Waits));
    world.rules.answered(&mut first, at(2_001));
    world.rules.done(first, at(2_001));
    let told = world.may_ask(prometheus("one"), For::Watch, 2_002);
    assert!(matches!(told, Told::Not(Problem::NobodySignedIn)), "{told:?}");
    let charts = world.asks_at(prometheus("one"), 2_003);
    assert_eq!(world.stand("two", 2_003), Stand::Behind("one".into()));
    world.rules.done(charts, at(2_004));
}

#[test]
fn a_query_that_takes_long_is_no_sign_in() {
    let mut world = World::new(4);
    world.answers("aws", 1);
    // The first may be: this way has a program of its own.
    let mut first = world.asks_at(prometheus("aws"), 10);
    assert_eq!(world.stand("aws", 17), Stand::Open);
    assert_eq!(world.stand("aws", 18), Stand::NeedsSignIn);
    world.rules.answered(&mut first, at(20));
    world.rules.done(first, at(20));
    let slow = world.asks_at(prometheus("aws"), 30);
    assert_eq!(world.stand("aws", 60), Stand::Open);
    world.rules.done(slow, at(60));
    // Closed and opened again it is another.
    assert_eq!(world.rules.idle(at(700)).len(), 2);
    let _again = world.asks_at(prometheus("aws"), 710);
    assert_eq!(world.stand("aws", 718), Stand::NeedsSignIn);
}
