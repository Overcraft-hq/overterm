//! Where an object leads outside of its cluster: the addresses of an Ingress, and a container
//! of a pod's or a workload's as this computer's Docker would run it, or look into its image.
//!
//! Read from the object alone. A Secret or a ConfigMap is named and never read, and a value
//! that looks like a password isn't copied.

use overterm_masking::arguments::mask_arguments;
use overterm_masking::has_credential;
use overterm_masking::names::{is_secret, mask_url};
use serde_json::Value;

use crate::object::{each, text, texts, whole};

/// Kubernetes' own mark of the container that is meant where none is named.
const DEFAULT: &str = "kubectl.kubernetes.io/default-container";

/// Where an Ingress is reached: each rule's host at its first plain path, by https where the
/// Ingress has a certificate for it; else the address that its controller gave it.
pub fn addresses(ingress: &Value) -> Vec<String> {
    let spec = &ingress["spec"];
    let sealed: Vec<String> =
        each(&spec["tls"]).flat_map(|it| texts(&it["hosts"])).map(|it| it.to_lowercase()).collect();
    let mut all: Vec<String> = Vec::new();
    let add = |all: &mut Vec<String>, scheme: &str, host: &str, path: &str| {
        let address = format!("{scheme}://{host}{path}");
        if !all.contains(&address) {
            all.push(address);
        }
    };
    for rule in each(&spec["rules"]) {
        // One with a star names no one page.
        let Some(host) = text(&rule["host"]).map(str::to_lowercase).filter(|it| is_host(it)) else {
            continue;
        };
        let scheme = if sealed.contains(&host) { "https" } else { "http" };
        let path = each(&rule["http"]["paths"]).next().and_then(|it| it["path"].as_str());
        add(&mut all, scheme, &host, plain(path));
    }
    if !all.is_empty() {
        return all;
    }
    let scheme = if each(&spec["tls"]).next().is_none() { "http" } else { "https" };
    for entry in each(&ingress["status"]["loadBalancer"]["ingress"]) {
        let ip = text(&entry["ip"]).and_then(|it| it.parse::<std::net::IpAddr>().ok());
        let host = text(&entry["hostname"]).filter(|it| is_host(it));
        match (host, ip) {
            (Some(host), _) => add(&mut all, scheme, host, "/"),
            (None, Some(std::net::IpAddr::V6(ip))) => {
                add(&mut all, scheme, &format!("[{ip}]"), "/")
            }
            (None, Some(ip)) => add(&mut all, scheme, &ip.to_string(), "/"),
            (None, None) => {}
        }
    }
    all
}

fn is_host(text: &str) -> bool {
    let is_plain = |it: char| it.is_ascii_alphanumeric() || matches!(it, '.' | '-');
    !text.is_empty()
        && text.len() <= 253
        && !text.starts_with(['.', '-'])
        && text.chars().all(is_plain)
}

/// One that is written as a pattern is no page.
fn plain(path: Option<&str>) -> &str {
    let is_plain = |it: char| it.is_ascii_alphanumeric() || "/-._~%@:,;=&!'".contains(it);
    path.filter(|it| it.starts_with('/') && it.chars().all(is_plain)).unwrap_or("/")
}

/// The object as a pod reads: a pod as it is, else what a workload makes its pods of.
fn like_a_pod(object: &Value) -> &Value {
    let spec = &object["spec"];
    [&spec["jobTemplate"]["spec"]["template"], &spec["template"]]
        .into_iter()
        .find(|it| it["spec"].is_object())
        .unwrap_or(object)
}

/// A container as Docker would have it here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Container {
    pub name: String,
    pub image: String,
    /// The one that the cluster ran, `sha256:…`.
    pub digest: Option<String>,
    /// The words of `docker` that run it here.
    pub runs: Vec<String>,
    /// What isn't as it is in the cluster, a sentence each.
    pub notes: Vec<String>,
}

/// Its containers, the one that is meant by itself first.
pub fn containers(object: &Value) -> Vec<Container> {
    let pod = like_a_pod(object);
    let meant = pod["metadata"]["annotations"][DEFAULT].as_str();
    let all = each(&pod["spec"]["containers"]).filter_map(|it| container(object, pod, it));
    let mut all: Vec<_> = all.collect();
    all.sort_by_key(|it| Some(&*it.name) != meant);
    all
}

fn container(object: &Value, pod: &Value, spec: &Value) -> Option<Container> {
    let (name, image) = (text(&spec["name"])?, text(&spec["image"])?);
    // Whatever else it is, it must not be read as one of docker's options.
    if image.starts_with('-') || image.chars().any(|it| it.is_whitespace() || it.is_control()) {
        return None;
    }
    let ran = each(&pod["status"]["containerStatuses"]).find(|it| it["name"] == spec["name"]);
    let digest = ran.and_then(|it| text(&it["imageID"])?.rsplit_once('@').map(|it| it.1));
    let digest = digest.filter(|it| is_digest(it)).map(ToOwned::to_owned);
    let (mut runs, mut notes) = (words(["run", "--rm", "-it"]), Vec::new());
    let env = Env::of(object, pod, spec);
    for port in each(&spec["ports"]) {
        let Some(number) = whole(&port["containerPort"]).filter(|it| (1..=65_535).contains(it))
        else {
            continue;
        };
        let end = match text(&port["protocol"]).unwrap_or("TCP") {
            "UDP" => "/udp",
            "SCTP" => "/sctp",
            _ => "",
        };
        let pair = format!("127.0.0.1:{number}:{number}{end}");
        if !runs.contains(&pair) {
            runs.extend(["-p".into(), pair]);
        }
    }
    for (key, value) in &env.copied {
        runs.extend(["-e".into(), format!("{key}={value}")]);
    }
    // By its name alone docker takes it from the shell that it runs in.
    for (key, _) in &env.asked {
        runs.extend(["-e".into(), key.clone()]);
    }
    if !env.asked.is_empty() {
        let each = env.asked.iter().map(|(key, from)| format!("{key} ({from})"));
        let all = each.collect::<Vec<_>>().join(", ");
        notes.push(format!("Not copied, set them in the tab before you run it: {all}."));
    }
    if !env.left.is_empty() {
        notes.push(format!("Left out, the cluster sets them: {}.", env.left.join(", ")));
    }
    let from = each(&spec["envFrom"]).filter_map(|it| {
        let secret = text(&it["secretRef"]["name"]).map(|it| format!("Secret {it}"));
        secret.or_else(|| text(&it["configMapRef"]["name"]).map(|it| format!("ConfigMap {it}")))
    });
    let from: Vec<_> = from.collect();
    if !from.is_empty() {
        let all = from.join(", ");
        notes.push(format!("It takes every key of {all} too, which weren't read."));
    }
    let own = [texts(&spec["command"]), texts(&spec["args"])];
    let (command, args) = (own[0].len(), own.concat());
    let said: Option<Vec<String>> = args.iter().map(|it| env.expanded(it)).collect();
    match said.filter(|it| mask_arguments(it) == *it && !it.iter().any(|it| has_credential(it))) {
        Some(said) => {
            let (program, rest) = said.split_at(command.min(1));
            if let Some(program) = program.first() {
                runs.extend(["--entrypoint".into(), program.clone()]);
            }
            runs.push(image.to_owned());
            runs.extend_from_slice(rest);
        }
        None => {
            runs.push(image.to_owned());
            notes.push("Its command has what looks like a password: it wasn't copied.".into());
        }
    }
    let mounts = each(&spec["volumeMounts"]).filter_map(|it| text(&it["mountPath"]));
    let mounts: Vec<_> = mounts.collect();
    if !mounts.is_empty() {
        notes.push(format!("Nothing is mounted at {}.", mounts.join(", ")));
    }
    Some(Container { name: name.into(), image: image.into(), digest, runs, notes })
}

fn words<const N: usize>(all: [&str; N]) -> Vec<String> {
    all.map(ToOwned::to_owned).to_vec()
}

fn is_digest(text: &str) -> bool {
    let hex = text.strip_prefix("sha256:");
    hex.is_some_and(|it| it.len() == 64 && it.chars().all(|it| it.is_ascii_hexdigit()))
}

/// What a container's environment is here.
#[derive(Default)]
struct Env {
    copied: Vec<(String, String)>,
    /// What the person has to say, and where the cluster has it.
    asked: Vec<(String, String)>,
    left: Vec<String>,
}

impl Env {
    fn of(object: &Value, pod: &Value, container: &Value) -> Self {
        let mut all = Self::default();
        for entry in each(&container["env"]) {
            let Some(key) = text(&entry["name"]).filter(|it| is_name(it)) else { continue };
            // A later one of the same name wins.
            all.copied.retain(|it| it.0 != key);
            all.asked.retain(|it| it.0 != key);
            all.left.retain(|it| it != key);
            let from = &entry["valueFrom"];
            let of = |sort: &str, it: &Value| {
                let name = |it: &Value| text(it).unwrap_or("?").to_owned();
                format!("{sort} {}, key {}", name(&it["name"]), name(&it["key"]))
            };
            if from["secretKeyRef"].is_object() {
                all.asked.push((key.into(), of("Secret", &from["secretKeyRef"])));
            } else if from["configMapKeyRef"].is_object() {
                all.asked.push((key.into(), of("ConfigMap", &from["configMapKeyRef"])));
            } else if from.is_object() {
                let value = match from["fieldRef"]["fieldPath"].as_str() {
                    Some("metadata.name") => text(&object["metadata"]["name"]),
                    Some("metadata.namespace") => text(&object["metadata"]["namespace"]),
                    Some("spec.nodeName") => text(&pod["spec"]["nodeName"]),
                    Some("spec.serviceAccountName") => text(&pod["spec"]["serviceAccountName"]),
                    _ => None,
                };
                match value {
                    Some(value) => all.copied.push((key.into(), value.into())),
                    None => all.left.push(key.into()),
                }
            } else {
                let value = entry["value"].as_str().unwrap_or_default();
                match all.expanded(value) {
                    Some(it) if !looks_secret(key, &it) => all.copied.push((key.into(), it)),
                    _ => all.asked.push((key.into(), "it looks like a password".into())),
                }
            }
        }
        all
    }

    /// `$(NAME)` as the cluster fills it in. `None`: one that wasn't copied is in it.
    fn expanded(&self, value: &str) -> Option<String> {
        let (mut said, mut rest) = (String::new(), value);
        while let Some(at) = rest.find('$') {
            said.push_str(&rest[..at]);
            rest = &rest[at + 1..];
            if let Some(after) = rest.strip_prefix('$') {
                said.push('$');
                rest = after;
            } else if let Some((name, after)) =
                rest.strip_prefix('(').and_then(|it| it.split_once(')'))
            {
                if self.asked.iter().any(|it| it.0 == name) {
                    return None;
                }
                match self.copied.iter().find(|it| it.0 == name) {
                    Some((_, value)) => said.push_str(value),
                    None => said.push_str(&format!("$({name})")),
                }
                rest = after;
            } else {
                said.push('$');
            }
        }
        said.push_str(rest);
        Some(said)
    }
}

fn is_name(key: &str) -> bool {
    let is_plain = |it: char| it.is_ascii_alphanumeric() || matches!(it, '_' | '.' | '-');
    !key.is_empty() && !key.starts_with('-') && key.chars().all(is_plain)
}

fn looks_secret(key: &str, value: &str) -> bool {
    !value.is_empty() && (is_secret(key) || mask_url(value) != value || has_credential(value))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_ingress_is_reached_by_its_hosts() {
        let rule = |host: &str, path: &str| json!({ "host": host, "http": { "paths": [{ "path": path }] } });
        let given =
            json!({ "loadBalancer": { "ingress": [{ "ip": "10.0.0.1" }, { "ip": "fd00::1" }] } });
        let it = json!({
            "spec": {
                "tls": [{ "hosts": ["Shop.acme.example"] }],
                "rules": [rule("shop.acme.example", "/"), rule("till.acme.example", "/api(/|$)(.*)"),
                    rule("*.acme.example", "/"), rule("evil.example/@x", "/"), rule("till.acme.example", "/")],
            },
            "status": given,
        });
        assert_eq!(addresses(&it), ["https://shop.acme.example/", "http://till.acme.example/"]);
        let bare = json!({ "spec": { "rules": [{ "http": {} }] }, "status": given });
        assert_eq!(addresses(&bare), ["http://10.0.0.1/", "http://[fd00::1]/"]);
        assert!(addresses(&json!({})).is_empty());
    }

    #[test]
    fn a_container_is_run_here_without_what_is_secret() {
        let digest = format!("sha256:{}", "a".repeat(64));
        let pod = json!({
            "metadata": { "name": "cart-7f9", "namespace": "shop" },
            "spec": { "containers": [{
                "name": "app", "image": "git.acme.example/cart:1.4",
                "command": ["/app", "serve"], "args": ["--port=$(PORT)", "$$x $(ELSE)"],
                "ports": [{ "containerPort": 8080 }, { "containerPort": 53, "protocol": "UDP" }],
                "env": [
                    { "name": "PORT", "value": "8080" }, { "name": "LOG", "value": "debug" },
                    { "name": "LOG", "value": "info" },
                    { "name": "DB_PASSWORD", "value": "hunter22" },
                    { "name": "DATABASE_URL", "value": "postgres://shop:hunter22@db/shop" },
                    { "name": "TOKEN", "valueFrom": { "secretKeyRef": { "name": "auth", "key": "token" } } },
                    { "name": "MODE", "valueFrom": { "configMapKeyRef": { "name": "cart", "key": "mode" } } },
                    { "name": "ME", "valueFrom": { "fieldRef": { "fieldPath": "metadata.name" } } },
                    { "name": "IP", "valueFrom": { "fieldRef": { "fieldPath": "status.podIP" } } },
                    { "name": "-v", "value": "/:/host" },
                ],
                "envFrom": [{ "secretRef": { "name": "more" } }],
                "volumeMounts": [{ "mountPath": "/data" }],
            }, { "name": "bad", "image": "--privileged" }] },
            "status": { "containerStatuses": [
                { "name": "app", "imageID": format!("git.acme.example/cart@{digest}") }] },
        });
        let [it] = &containers(&pod)[..] else { panic!("one of them has an image") };
        assert_eq!(it.digest, Some(digest));
        assert_eq!(
            it.runs.join(" "),
            "run --rm -it -p 127.0.0.1:8080:8080 -p 127.0.0.1:53:53/udp -e PORT=8080 -e LOG=info \
             -e ME=cart-7f9 -e DB_PASSWORD -e DATABASE_URL -e TOKEN -e MODE --entrypoint /app \
             git.acme.example/cart:1.4 serve --port=8080 $x $(ELSE)"
        );
        let notes = it.notes.join("\n");
        assert!(!notes.contains("hunter22"), "{notes}");
        for said in [
            "TOKEN (Secret auth, key token)",
            "MODE (ConfigMap cart, key mode)",
            ": IP.",
            "Secret more",
            "/data",
        ] {
            assert!(notes.contains(said), "{said}: {notes}");
        }
    }

    #[test]
    fn a_command_with_a_password_is_not_copied() {
        let of = |args: &[&str]| {
            let env = json!([{ "name": "PASS", "value": "hunter22" }]);
            let one = json!({ "name": "cache", "image": "redis:7", "args": args, "env": env });
            let other = json!({ "name": "side", "image": "side:1" });
            let template = json!({ "spec": { "containers": [other, one] },
                "metadata": { "annotations": { DEFAULT: "cache" } } });
            containers(&json!({ "spec": { "template": template } }))
        };
        for args in [["--requirepass", "hunter22"], ["--requirepass", "$(PASS)"]] {
            let all = of(&args);
            assert_eq!(all[0].name, "cache", "the one that is meant");
            assert_eq!(all[0].runs.join(" "), "run --rm -it -e PASS redis:7");
            assert!(all[0].notes.last().unwrap().contains("password"));
        }
        assert_eq!(of(&["--save", ""])[0].runs.last().unwrap(), "");
    }
}
