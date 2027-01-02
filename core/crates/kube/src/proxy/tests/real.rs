//! The `kubectl` that is installed, told what the app tells it. Its kubeconfig is
//! the test's own, and names a server of the test's own.
//!
//! On Windows these also ask whether it can be done like this there at all: whether
//! `kubectl` makes a socket and whether we can read it. Who else can, `rights` asks.

use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use socket2::{Domain, SockAddr, Socket, Type};

use overterm_kube_prometheus::service::Service;
use overterm_kube_rows::problem::Problem;
use overterm_net::Method;

use super::World;
use super::server::Server;
use crate::change::{REVIEWS, Request};
use crate::told::{Lets, Only};
use crate::ways::tests::until;
use crate::{Proxy, Way};

/// A server and a proxy to it; `None` where there is no `kubectl`.
fn proxy() -> Option<(World, Server, Proxy)> {
    proxy_to(Lets::Cluster)
}

fn proxy_to(lets: Lets) -> Option<(World, Server, Proxy)> {
    let server = Server::start();
    let world = World::new(&format!(
        "clusters: [{{name: shop, cluster: {{server: 'http://{}'}}}}]\n\
         contexts: [{{name: shop, context: {{cluster: shop, user: nobody}}}}]\n\
         users: [{{name: nobody, user: {{}}}}]\n",
        server.address
    ));
    let kubectl = world.has_kubectl()?;
    let proxy = world.open_to(&kubectl, "shop", lets).expect("kubectl makes a socket");
    Some((world, server, proxy))
}

pub(super) fn connect(socket: &Path) -> std::io::Result<Socket> {
    let stream = Socket::new(Domain::UNIX, Type::STREAM, None)?;
    stream.connect(&SockAddr::unix(socket)?)?;
    stream.set_read_timeout(Some(Duration::from_secs(20)))?;
    Ok(stream)
}

/// The status it answers with.
fn ask(socket: &Path, method: &str, path: &str, host: &str) -> u16 {
    let mut stream = connect(socket).expect("the socket takes a connection");
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = String::new();
    // It may close before it read all that it refuses.
    let since = std::time::Instant::now();
    let ended = stream.read_to_string(&mut answer);
    // On Windows the end of one of some fifty wasn't heard, though its answer was whole.
    if since.elapsed() > Duration::from_secs(5) {
        eprintln!("{method} {path} as {host}: {ended:?} after {:?}: {answer:?}", since.elapsed());
    }
    let status = answer.split(' ').nth(1).and_then(|status| status.parse().ok());
    status.unwrap_or_else(|| panic!("{method} {path}: {answer:?}"))
}

#[test]
fn only_reading_goes_through_and_never_into_what_runs_there() {
    let Some((_world, server, proxy)) = proxy() else { return };
    let socket = proxy.socket().to_owned();
    let pods = "/api/v1/namespaces/shop/pods";
    assert_eq!(ask(&socket, "GET", pods, "localhost"), 200);
    assert_eq!(server.asked(), [format!("GET {pods}")]);

    let writes = [
        "POST", "PUT", "PATCH", "DELETE", "OPTIONS", "HEAD", "post", "Delete", "PROPFIND", "GETS",
        "G", "GE",
    ];
    for method in writes {
        assert_eq!(ask(&socket, method, pods, "localhost"), 403, "{method}");
    }
    for inside in [
        "/api/v1/namespaces/shop/pods/cart/exec?command=sh",
        "/api/v1/namespaces/shop/pods/cart/attach",
        "/api/v1/namespaces/shop/pods/cart/portforward",
        "/api/v1/namespaces/shop/pods/cart:80/proxy/",
        "/api/v1/namespaces/shop/pods/a%2Fb/exec",
        "/api/v1/namespaces/shop/pods/cart/%65xec",
        "/api/v1/namespaces/shop/services/cart:80/proxy/",
        "/api/v1/nodes/one/proxy/stats/summary",
        "/apis/subresources.kubevirt.io/v1/namespaces/shop/virtualmachineinstances/a/console",
    ] {
        assert_eq!(ask(&socket, "GET", inside, "localhost"), 403, "{inside}");
    }
    for around in
        ["//api/v1/namespaces/shop/pods/cart/exec", "/api/v1/namespaces/shop/pods/cart/./exec"]
    {
        assert!(!(200..300).contains(&ask(&socket, "GET", around, "localhost")), "{around}");
    }
    for host in ["shop.example", "127.0.0.1", "localhost.shop.example"] {
        assert_eq!(ask(&socket, "GET", pods, host), 403, "{host}");
    }
    assert_eq!(server.asked().len(), 1, "{:?}", server.asked());

    assert!(proxy.is_running());
    drop(proxy);
    assert!(!socket.exists() && std::fs::symlink_metadata(&socket).is_err(), "it is removed");
    assert!(connect(&socket).is_err());
}

#[test]
fn of_prometheus_only_its_queries_go_through() {
    let service = Service::new("monitoring", "prometheus", "9090").unwrap();
    let Some((_world, server, proxy)) = proxy_to(Lets::Prometheus(&service)) else { return };
    let get = |path: &str| ask(proxy.socket(), "GET", path, "localhost");
    let services = "/api/v1/namespaces/monitoring/services";
    let root = format!("{services}/prometheus:9090/proxy/api/v1");
    let queries =
        [format!("{root}/query?query=up"), format!("{root}/query_range?query=up&step=5m")];
    for query in &queries {
        assert_eq!(get(query), 200, "{query}");
    }
    assert_eq!(server.asked(), queries.clone().map(|query| format!("GET {query}")));

    for method in ["POST", "PUT", "DELETE", "HEAD", "OPTIONS", "Get", "GETS"] {
        assert_eq!(ask(proxy.socket(), method, &queries[0], "localhost"), 403, "{method}");
    }
    for path in [
        // What else it has.
        &format!("{root}/query_exemplars?query=up"),
        &format!("{root}/queries"),
        &format!("{root}/query/"),
        &format!("{root}/query%0A"),
        &format!("{root}/query%3Fquery=up"),
        &format!("{root}/labels"),
        &format!("{root}/admin/tsdb/delete_series?match[]=up"),
        &format!("{root}/admin/tsdb/snapshot"),
        &format!("{services}/prometheus:9090/proxy/-/quit"),
        &format!("{services}/prometheus:9090/proxy/"),
        // Another Service, port or namespace, and names that begin or end the same.
        &format!("{services}/grafana:80/proxy/api/v1/query"),
        &format!("{services}/prometheus-operated:9090/proxy/api/v1/query"),
        &format!("{services}/my-prometheus:9090/proxy/api/v1/query"),
        &format!("{services}/https:prometheus:9090/proxy/api/v1/query"),
        &format!("{services}/prometheus:90900/proxy/api/v1/query"),
        &format!("{services}/prometheus:80/proxy/api/v1/query"),
        &format!("{services}/prometheus/proxy/api/v1/query"),
        "/api/v1/namespaces/monitoring-2/services/prometheus:9090/proxy/api/v1/query",
        "/api/v1/namespaces/shop/services/prometheus:9090/proxy/api/v1/query",
        // The cluster itself.
        "/version",
        "/api/v1/namespaces/shop/pods",
        "/api/v1/namespaces/shop/secrets",
        services,
        &format!("{services}/prometheus"),
        "/api/v1/namespaces/shop/pods/cart/exec?command=sh",
        &format!("/api/v1/namespaces/shop/secrets?x={root}/query"),
        &format!("/api/v1/namespaces/shop/secrets{root}/query"),
    ] {
        assert_eq!(get(path), 403, "{path}");
    }
    // Ways around it: refused, or sent back to be asked otherwise, which isn't done.
    for path in [
        &format!("{root}/query/../admin/tsdb/snapshot"),
        &format!("{root}/query/../../../../../../../secrets"),
        &format!("{root}/query/%2e%2e/admin/tsdb/snapshot"),
        &format!("{root}/query%2F..%2Fadmin/tsdb/snapshot"),
        &format!("{root}/%71uery/..%2fseries"),
        &format!("/api/v1/secrets/..{}", &root["/api/v1".len()..]),
        &format!("/{root}/query"),
        &format!("/api/v1/namespaces/shop/secrets/{root}/query"),
        &format!("{root}//query"),
        &format!("{root}/./query"),
    ] {
        assert!(!(200..300).contains(&get(path)), "{path}");
    }
    for host in ["shop.example", "127.0.0.1", "localhost.shop.example"] {
        assert_eq!(ask(proxy.socket(), "GET", &queries[0], host), 403, "{host}");
    }
    assert_eq!(server.asked().len(), 2, "{:?}", server.asked());

    // Where it sends us, `kubectl` doesn't go.
    server.says("HTTP/1.1 302 Found\r\nLocation: /api/v1/secrets\r\nContent-Length: 0\r\n\r\n");
    assert_eq!(get(&queries[0]), 302);
    assert_eq!(server.asked().len(), 3);
}

/// What a change's own proxy lets through is that request and no other.
#[test]
fn of_a_change_only_that_one_request_goes_through() {
    let request = |method, path: &str| Request {
        method,
        path: path.into(),
        query: "",
        content_type: "application/json",
        body: Vec::new(),
    };
    let only = |method, path: &str| Only::of(&request(method, path), &[]);
    let cart = "/apis/apps/v1/namespaces/shop/deployments/cart";
    let patches = only(Method::PATCH, cart);
    let Some((_world, server, proxy)) = proxy_to(Lets::Only(&patches)) else { return };
    let sends = |method: &str, path: &str| ask(proxy.socket(), method, path, "localhost");
    let whole = format!("{cart}?fieldManager=overterm");
    assert_eq!(sends("PATCH", &whole), 200);
    assert_eq!(server.asked(), [format!("PATCH {whole}")]);
    for method in ["GET", "POST", "PUT", "DELETE", "HEAD", "OPTIONS", "patch", "PATC", "PATCHES"] {
        assert_eq!(sends(method, cart), 403, "{method}");
    }
    for path in [
        "/apis/apps/v1/namespaces/shop/deployments/cart2",
        "/apis/apps/v1/namespaces/shop/deployments/my-cart",
        "/apis/apps/v1/namespaces/shop/deployments/cart/scale",
        "/apis/apps/v1/namespaces/shop/deployments/cart%0A",
        "/apis/apps/v1/namespaces/shop/deployments/cart/",
        "/apis/apps/v1/namespaces/shop/deployments",
        "/apis/apps/v1/namespaces/payments/deployments/cart",
        "/apis/apps/v1/namespaces/shop/statefulsets/cart",
        "/apis/apps/v1/namespaces/shop/deployments/till?x=/apis/apps/v1/namespaces/shop/deployments/cart",
        "/x/apis/apps/v1/namespaces/shop/deployments/cart",
        "/api/v1/namespaces/shop/secrets/cart",
        "/version",
    ] {
        assert_eq!(sends("PATCH", path), 403, "{path}");
    }
    for path in [
        "/apis/apps/v1/namespaces/shop/deployments/cart/../till",
        "//apis/apps/v1/namespaces/shop/deployments/cart",
        "/apis/apps/v1/namespaces/shop/deployments/%2e%2e/deployments/cart",
    ] {
        assert!(!(200..300).contains(&sends("PATCH", path)), "{path}");
    }
    assert_eq!(ask(proxy.socket(), "PATCH", cart, "shop.example"), 403);
    assert_eq!(server.asked().len(), 1, "{:?}", server.asked());
    drop(proxy);

    // A name with signs that a pattern, or a list of them, has a use for.
    let role = "/apis/rbac.authorization.k8s.io/v1/clusterroles/system%3Aa%2C.%2A";
    let deletes = only(Method::DELETE, role);
    let Some((_world, server, proxy)) = proxy_to(Lets::Only(&deletes)) else { return };
    let sends = |method: &str, path: &str| ask(proxy.socket(), method, path, "localhost");
    assert_eq!(sends("DELETE", role), 200);
    let others = "/apis/rbac.authorization.k8s.io/v1/clusterroles";
    for name in ["", "/system%3Aa", "/system%3Aa%2Cxx", "/.%2A", "/view", "/system%3Aa%2C.%2Ab"] {
        assert_eq!(sends("DELETE", &format!("{others}{name}")), 403, "{name}");
    }
    assert_eq!(sends("PATCH", role), 403);
    assert_eq!(server.asked().len(), 1, "{:?}", server.asked());
    drop(proxy);

    // A yes to several is to each of them and to no other.
    let pods = "/api/v1/namespaces/shop/pods";
    let two = [&format!("{pods}/a"), &format!("{pods}/b%2C1")];
    let two = two.map(|path| request(Method::DELETE, path));
    let several = Only::of(&two[0], &two[1..]);
    let Some((_world, server, proxy)) = proxy_to(Lets::Only(&several)) else { return };
    let sends = |method: &str, path: &str| ask(proxy.socket(), method, path, "localhost");
    assert_eq!([sends("DELETE", &two[0].path), sends("DELETE", &two[1].path)], [200, 200]);
    for path in [pods, &format!("{pods}/b"), &format!("{pods}/a%2C1"), &format!("{pods}/c")] {
        assert_eq!(sends("DELETE", path), 403, "{path}");
    }
    assert_eq!(sends("GET", &two[0].path), 403);
    assert_eq!(server.asked().len(), 2, "{:?}", server.asked());
    drop(proxy);

    let review = only(Method::POST, REVIEWS);
    let Some((_world, _server, proxy)) = proxy_to(Lets::Only(&review)) else { return };
    let sends = |method: &str, path: &str| ask(proxy.socket(), method, path, "localhost");
    assert_eq!(sends("POST", REVIEWS), 200);
    assert_eq!(sends("GET", REVIEWS), 403);
    assert_eq!(sends("POST", "/apis/authorization.k8s.io/v1/subjectaccessreviews"), 403);
    assert_eq!(sends("POST", "/api/v1/namespaces/shop/pods"), 403);
}

/// `kubectl` makes it. On Unix it keeps the socket to the person itself; on Windows the
/// folder says who may open it.
#[test]
fn a_socket_in_a_folder_of_everybodys_is_used_only_where_it_is_ours_yet() {
    let world = World::new(super::PLAIN);
    let Some(kubectl) = world.has_kubectl() else { return };
    let folder = world.home.join("everybodys");
    std::fs::create_dir(&folder).unwrap();
    super::open_to_everybody(&folder);
    let shop = world.context("shop");
    let cancel = overterm_platform::process::Cancel::new();
    let opened = Proxy::open_in(&folder, &world.processes, &kubectl, &shop, Lets::Cluster, &cancel);
    if cfg!(windows) {
        let folder = folder.display().to_string();
        assert_eq!(opened.unwrap_err(), Problem::OpenToOthers { folder });
        until("it is ended", || world.processes.running().is_empty());
    } else {
        assert!(opened.is_ok(), "{opened:?}");
    }
}

/// The app's own client of such a socket. On Windows it is one of ours too, for tokio has
/// none there.
#[test]
fn the_apps_own_client_asks_by_the_socket() {
    use futures::executor::block_on;
    use overterm_net::{Cancel, Error, Request as Asks};

    let Some((_world, server, proxy)) = proxy() else { return };
    let net = crate::ways::tests::net();
    let transport = net.transport(proxy.address(), "localhost");
    let get = |path: &str| transport.send(Asks::get(path), &Cancel::new());
    let answer = block_on(get("/version")).unwrap();
    assert_eq!((answer.status, &answer.body[..]), (200, &b"{}"[..]));
    let post = Asks::new(Method::POST, "/version");
    assert_eq!(block_on(transport.send(post, &Cancel::new())).unwrap().status, 403);

    // More than one read of it holds, many times at once.
    let long = "x".repeat(3 << 20);
    server.says(&format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{long}", long.len()));
    let all = futures::future::join_all((0..12).map(|_| get("/apis")));
    for answer in block_on(all) {
        assert!(answer.unwrap().body == long.as_bytes());
    }

    drop(proxy);
    let gone = block_on(get("/version")).unwrap_err();
    assert!(matches!(gone, Error::Unreachable(_)), "{gone:?}");
}
