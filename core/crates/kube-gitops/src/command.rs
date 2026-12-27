//! The line that asks Argo CD's or Flux's own program for what a row shows. A
//! person copies it and runs it, or doesn't: nothing here does.

use overterm_command_line::quote::quoted;

use crate::app::{AppKey, MemberKey};
use crate::object::{Key, Role};
use crate::section::Of;

/// `None` for what neither program knows by a name, and for a name that would be
/// read as an option.
pub fn of(row: &Of, context: &str) -> Option<String> {
    match row {
        Of::Object(key) => of_object(key, context),
        Of::App(key) => of_app(key),
    }
}

fn of_object(key: &Key, context: &str) -> Option<String> {
    let what = match key.role {
        Role::Application => None,
        Role::ApplicationSet => return None,
        Role::Kustomization => Some("kustomization"),
        Role::HelmRelease => Some("helmrelease"),
        Role::GitRepository => Some("source git"),
        Role::OciRepository => Some("source oci"),
        Role::HelmRepository => Some("source helm"),
        Role::HelmChart => Some("source chart"),
        Role::Bucket => Some("source bucket"),
    };
    let (name, namespace) = (word(&key.name)?, word(key.namespace.as_ref()?)?);
    let context = quoted(context);
    Some(match what {
        Some(what) => format!("flux get {what} {name} -n {namespace} --context {context}"),
        None => format!(
            "argocd app get {name} --app-namespace {namespace} --core --kube-context {context}"
        ),
    })
}

/// It asks the Argo CD a person is signed in to, and never this cluster, which has
/// no Application to say anything.
fn of_app(key: &AppKey) -> Option<String> {
    let name = word(&key.app.name)?;
    Some(match &key.app.namespace {
        Some(namespace) => {
            format!("argocd app get {name} --app-namespace {}", word(namespace)?)
        }
        None => format!("argocd app get {name}"),
    })
}

/// Asks `kubectl` for all there is to say of an object.
pub(crate) fn describe(object: &MemberKey, context: &str) -> Option<String> {
    let kind = object.kind.name().to_lowercase();
    let kind = match object.kind.group() {
        "" => kind,
        group => format!("{kind}.{group}"),
    };
    let (namespace, name) = (word(object.namespace.as_ref()?)?, word(&object.name)?);
    let (context, kind) = (quoted(context), word(&kind)?);
    Some(format!("kubectl --context {context} -n {namespace} describe {kind} {name}"))
}

fn word(name: &str) -> Option<String> {
    (!name.is_empty() && !name.starts_with('-')).then(|| quoted(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracking::Instance;

    #[test]
    fn the_line_of_an_object() {
        let of = |role, name: &str, context| {
            super::of(&Of::Object(Key::new(role, Some("flux-system"), name)), context)
        };
        for (role, line) in [
            (Role::Kustomization, "kustomization"),
            (Role::HelmRelease, "helmrelease"),
            (Role::GitRepository, "source git"),
            (Role::OciRepository, "source oci"),
            (Role::HelmRepository, "source helm"),
            (Role::HelmChart, "source chart"),
            (Role::Bucket, "source bucket"),
        ] {
            let line = format!("flux get {line} acme-web -n flux-system --context kind-fake");
            assert_eq!(of(role, "acme-web", "kind-fake"), Some(line));
        }
        assert_eq!(
            of(Role::Application, "acme-web", "acme ctx").as_deref(),
            Some(
                "argocd app get acme-web --app-namespace flux-system --core --kube-context 'acme ctx'"
            )
        );
        assert_eq!(of(Role::ApplicationSet, "acme-envs", "kind-fake"), None, "kubectl's instead");
        for name in ["--help", ""] {
            assert_eq!(of(Role::Kustomization, name, "kind-fake"), None, "{name}");
        }
        let nowhere = Of::Object(Key::new(Role::Kustomization, None, "acme-web"));
        assert_eq!(super::of(&nowhere, "kind-fake"), None);
        assert_eq!(
            of(Role::HelmRelease, "a;id", "x'y").as_deref(),
            Some(r"flux get helmrelease 'a;id' -n flux-system --context 'x'\''y'")
        );
    }

    #[test]
    fn the_line_of_an_app_asks_who_deploys_it() {
        let of = |namespace: Option<&str>, name: &str| {
            let app = Instance { namespace: namespace.map(Into::into), name: name.into() };
            let installation = Some("hub-b".into());
            super::of(&Of::App(AppKey { installation, app }), "kind-fake")
        };
        assert_eq!(of(None, "acme-pay").as_deref(), Some("argocd app get acme-pay"));
        assert_eq!(
            of(Some("team-a"), "acme-pay").as_deref(),
            Some("argocd app get acme-pay --app-namespace team-a")
        );
        assert_eq!(of(None, "--core"), None);
        assert_eq!(of(Some("-n"), "acme-pay"), None);
        assert_eq!(of(Some(""), "acme-pay"), None);
    }
}
