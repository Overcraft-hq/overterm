//! Lists and sign-ins through the `kubectl` that is installed, to a server that is
//! made up.

use std::time::Instant;

use futures::executor::ThreadPool;
use overterm_kube_fake::Fake;
use overterm_kube_rows::problem::Problem;

use super::*;
use crate::proxy::tests::World;
use crate::proxy::tests::server::Server;
use crate::ways::tests::net;
use crate::{Kubectls, Limits};

/// Time that goes on by itself, faster than it does: nobody waits eight seconds for a
/// test.
struct Fast(Instant);

const TIMES: u32 = 4;

impl Clock for Fast {
    fn now(&self) -> Now {
        let since = self.0.elapsed() * TIMES;
        Now { since, clock: 1_790_000_000_000 + since.as_millis() as i64 }
    }

    fn sleep_until(&self, then: Duration) -> BoxFuture<'static, ()> {
        let (wakes, sleeps) = futures::channel::oneshot::channel();
        let left = then.saturating_sub(self.now().since) / TIMES;
        std::thread::spawn(move || {
            std::thread::sleep(left);
            let _: Result<(), ()> = wakes.send(());
        });
        sleeps.map(|_| ()).boxed()
    }
}

/// Ways to the one server, as `kubectl` makes them.
fn ways(world: &World) -> Option<(Ways, ThreadPool)> {
    world.has_kubectl()?;
    let opens = Kubectls {
        platform: world.platform.clone(),
        processes: world.processes.clone(),
        environment: world.environment.clone(),
        helm: None,
        set: None,
    };
    let clock = Arc::new(Fast(Instant::now()));
    let ways = Ways::new(net(), clock, opens, Limits::default(), || {});
    ways.tell(&world.contexts());
    let pool = ThreadPool::builder().pool_size(2).create().unwrap();
    pool.spawn(ways.keep()).unwrap();
    Some((ways, pool))
}

#[test]
fn a_list_is_followed_through_kubectl() {
    let fake = Fake::start();
    fake.serves(acme());
    fake.list(DEFINITIONS, |definitions| definitions.streams = Streams::Serves);
    fake.list(PODS, |pods| {
        pods.streams = Streams::Serves;
        pods.put("shop", "cart", "Running");
    });
    let world = World::new(&format!(
        "clusters: [{{name: shop, cluster: {{server: 'http://{}'}}}}]\n\
         contexts: [{{name: shop, context: {{cluster: shop, user: nobody}}}}]\n\
         users: [{{name: nobody, user: {{}}}}]\n",
        fake.address()
    ));
    let Some((ways, pool)) = ways(&world) else { return };
    let contexts = world.contexts();
    let (client, runs) = Client::new(&ways, contexts.get("shop").unwrap(), For::Page, || {});
    pool.spawn(runs).unwrap();
    until("it knows what is served", || has_read(&client));
    let list = List::new(Kind::new("", "v1", "pods", true), Scope::all());
    let (kept, runs) = client.follow(Follow::new(list, seed()), || {});
    pool.spawn(runs).unwrap();
    until("the list is there", || rows(&kept) == ["shop/cart Running"]);
    until("both are watched", || fake.watches() == 2);
    // Each change comes as it happens, and isn't kept back on its way.
    for status in ["Pending", "Failed", "Running"] {
        fake.list(PODS, |pods| pods.put("shop", "cart", status));
        until("the change is there", || rows(&kept) == [format!("shop/cart {status}")]);
    }
    let refused = Ask { path: "/apis/nothing.acme.example".into(), accept: "application/json" };
    let answer = futures::executor::block_on(client.get(refused)).unwrap();
    assert_eq!(answer.code, 404, "the server's own, handed on");
    drop((kept, client));
    until("nothing is open", || fake.watches() == 0);

    // The server is gone: `kubectl` says so, in its words.
    drop(fake);
    let asks = || {
        let ask = Ask { path: "/version".into(), accept: "application/json" };
        let gone = ways.get(contexts.get("shop").unwrap(), For::Page, ask);
        futures::executor::block_on(gone).unwrap_err()
    };
    let mut why = asks();
    // What `kubectl` sends on a connection that the server is just closing breaks off.
    if matches!(why, Unanswered::NoWay(Problem::Broken(_))) {
        ways.retry(None, Occasion::Press);
        why = asks();
    }
    assert_eq!(why, Unanswered::NoWay(Problem::Unreachable));
    // It isn't known of what is asked by another way, until that says so too.
    ways.retry(None, Occasion::Press);
    let service = Service::new("monitoring", "prometheus", "9090").unwrap();
    let ask = service.instant("up", None);
    let gone = ways.get_of(&service, contexts.get("shop").unwrap(), For::Page, ask);
    let why = futures::executor::block_on(gone).unwrap_err();
    assert_eq!(why, Unanswered::NoWay(Problem::Unreachable));
}

/// What somebody put there may send us to where it isn't asked by itself.
#[test]
fn where_a_prometheus_sends_us_nobody_goes() {
    let server = Server::start();
    let world = World::new(&format!(
        "clusters: [{{name: shop, cluster: {{server: 'http://{}'}}}}]\n\
         contexts: [{{name: shop, context: {{cluster: shop, user: nobody}}}}]\n\
         users: [{{name: nobody, user: {{}}}}]\n",
        server.address
    ));
    let Some((ways, _pool)) = ways(&world) else { return };
    let contexts = world.contexts();
    let service = Service::new("monitoring", "prometheus", "9090").unwrap();
    let ask = service.instant("sum(up)", None);
    let get = || {
        let shop = contexts.get("shop").unwrap();
        futures::executor::block_on(ways.get_of(&service, shop, For::Page, ask.clone())).unwrap()
    };
    assert_eq!(get().body, b"{}");
    for to in [format!("http://{}/api/v1/secrets", server.address), "/api/v1/secrets".into()] {
        server.says(&format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n"));
        assert_eq!(get().code, 302);
    }
    assert_eq!(server.asked(), vec![format!("GET {}", ask.path); 3]);
}

/// `kubectl` runs a sign-in program only for a server it speaks TLS with, and before
/// it connects.
#[cfg(unix)]
#[test]
fn what_a_sign_in_program_does_is_known_through_kubectl() {
    use overterm_kube_rows::problem::Why;
    use std::os::unix::fs::PermissionsExt;
    let fake = Fake::start();
    let context =
        |name: &str| format!("- {{name: {name}, context: {{cluster: shop, user: {name}}}}}\n");
    let user = |name: &str, api: &str| {
        format!(
            "- {{name: {name}, user: {{exec: {{apiVersion: {api}, command: ./{name}, interactiveMode: Never}}}}}}\n"
        )
    };
    let all = ["fails", "waits"];
    let world = World::new(&format!(
        "clusters: [{{name: shop, cluster: {{server: 'https://{}', insecure-skip-tls-verify: true}}}}]\n\
         contexts:\n{}users:\n{}",
        fake.address(),
        all.map(context).concat(),
        all.map(|name| user(name, "client.authentication.k8s.io/v1")).concat(),
    ));
    let program = |name: &str, does: &str| {
        let path = world.home.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{does}\n")).unwrap();
        std::fs::set_permissions(&path, PermissionsExt::from_mode(0o755)).unwrap();
    };
    let (runs, pid) = (world.home.join("runs"), world.home.join("pid"));
    let fails = "echo x >> \"$HOME/runs\"; echo 'the token has expired: hunter22' >&2; exit 3";
    program("fails", fails);
    // It is this shell's child that waits.
    program("waits", "echo $$ > \"$HOME/pid\"; sleep 600; true");
    let Some((ways, pool)) = ways(&world) else { return };
    let contexts = world.contexts();
    let get = |name: &str| {
        let ask = Ask { path: "/version".into(), accept: "application/json" };
        ways.get(contexts.get(name).unwrap(), For::Page, ask)
    };
    let why = futures::executor::block_on(get("fails")).unwrap_err();
    assert_eq!(why, Unanswered::NoWay(Problem::NoCredentials(Some(Why::Expired))));
    assert!(!why.said("fails").contains("hunter22"));
    for _ in 0..3 {
        assert_eq!(futures::executor::block_on(get("fails")).unwrap_err(), why);
    }
    assert_eq!(std::fs::read_to_string(&runs).unwrap().lines().count(), 1, "run once");

    let waits = pool.spawn_with_handle(get("waits")).unwrap();
    until("it waits for its program", || pid.exists());
    let id = || std::fs::read_to_string(&pid).unwrap().trim().to_owned();
    until("it said which it is", || !id().is_empty());
    let is_there = || {
        let asked = std::process::Command::new("kill").args(["-0", &id()]).output();
        asked.unwrap().status.success()
    };
    assert!(is_there());
    until("a sign-in is said to be needed", || ways.stand("waits") == Stand::NeedsSignIn);
    // The person signs in at a terminal: `kubectl` ends, and its program with it.
    ways.signs_in_elsewhere("waits");
    until("the program is ended", || !is_there());
    let why = futures::executor::block_on(waits).unwrap_err();
    assert_eq!(why, Unanswered::NoWay(Problem::Closed));
    assert!(fake.asked().is_empty(), "nobody reached the server");
}
