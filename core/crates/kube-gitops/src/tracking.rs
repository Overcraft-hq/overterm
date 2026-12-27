//! Argo CD's mark on what it deploys, read as Argo CD reads it:
//! `<app>:<group>/<Kind>:<namespace>/<name>`.
//!
//! It counts only for the object it names. A Deployment's annotations are copied
//! to its ReplicaSets, and an operator copies its resource's to what it makes:
//! their marks name another, and say nothing of who deploys them.
//!
//! It is the cluster's text, and its names end in commands: only what Argo CD
//! would write is one. No name begins with a `-`, so none is taken for an option.

/// One mark.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TrackingId {
    pub app: Instance,
    /// Empty for the core group.
    pub group: String,
    pub kind: String,
    /// Of an object that is in none: the namespace its Application deploys to,
    /// which may be empty.
    pub namespace: String,
    pub name: String,
}

/// An Application as marks name it: its name alone where it lives in Argo CD's
/// own namespace, which nothing here says, and `<namespace>_<name>` elsewhere.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Instance {
    pub namespace: Option<String>,
    pub name: String,
}

/// An object by what it says of itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Identity<'a> {
    /// Empty for the core group.
    pub group: &'a str,
    pub kind: &'a str,
    /// `None` for an object that is in none.
    pub namespace: Option<&'a str>,
    pub name: &'a str,
}

const LONGEST: usize = 1024;
const LONGEST_NAME: usize = 253;
/// A namespace, a kind, a label's value.
const LONGEST_LABEL: usize = 63;

impl TrackingId {
    pub fn of(mark: &str) -> Option<Self> {
        if mark.len() > LONGEST {
            return None;
        }
        let mut parts = mark.split(':');
        let (app, what, place) = (parts.next()?, parts.next()?, parts.next()?);
        let (group, kind) = what.split_once('/')?;
        let (namespace, name) = place.split_once('/')?;
        let is_kind = !kind.is_empty()
            && kind.len() <= LONGEST_LABEL
            && kind.bytes().all(|byte| byte.is_ascii_alphanumeric());
        let is_one = parts.next().is_none()
            && is_kind
            && (group.is_empty() || is_name(group))
            && (namespace.is_empty() || is_label(namespace))
            && is_name(name);
        is_one.then_some(Self {
            app: Instance::of(app)?,
            group: group.into(),
            kind: kind.into(),
            namespace: namespace.into(),
            name: name.into(),
        })
    }

    /// Whether it names the object it is on.
    pub fn is_of(&self, object: &Identity) -> bool {
        (&*self.group, &*self.kind, &*self.name) == (object.group, object.kind, object.name)
            && object.namespace.is_none_or(|namespace| namespace == self.namespace)
    }
}

impl Instance {
    pub fn of(text: &str) -> Option<Self> {
        if text.len() > LONGEST_NAME {
            return None;
        }
        let (namespace, name) = match text.split_once('_') {
            Some((namespace, name)) => (Some(namespace), name),
            None => (None, text),
        };
        let is_one = is_name(name) && namespace.is_none_or(is_label);
        is_one.then(|| Self { namespace: namespace.map(Into::into), name: name.into() })
    }

    /// As a label says it, whose value is never longer.
    pub fn of_label(text: &str) -> Option<Self> {
        Self::of(text).filter(|_| text.len() <= LONGEST_LABEL)
    }
}

/// One part of a name: small letters and digits, and dashes between them.
fn is_part(text: &str) -> bool {
    let is_inside = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    let ends = (text.bytes().next(), text.bytes().last());
    ends.0.is_some_and(is_inside)
        && ends.1.is_some_and(is_inside)
        && text.bytes().all(|byte| is_inside(byte) || byte == b'-')
}

/// A namespace's name.
pub fn is_label(text: &str) -> bool {
    text.len() <= LONGEST_LABEL && is_part(text)
}

/// Most other objects' names: parts with dots between them.
pub fn is_name(text: &str) -> bool {
    text.len() <= LONGEST_NAME && text.split('.').all(is_part)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(mark: &str) -> TrackingId {
        TrackingId::of(mark).unwrap_or_else(|| panic!("{mark}"))
    }

    #[test]
    fn the_forms_argo_cd_writes() {
        let deployment = read("shop-checkout:apps/Deployment:payments/checkout-api");
        assert_eq!(deployment.app, Instance { namespace: None, name: "shop-checkout".into() });
        assert_eq!((&*deployment.group, &*deployment.kind), ("apps", "Deployment"));
        assert_eq!((&*deployment.namespace, &*deployment.name), ("payments", "checkout-api"));
        // The core group is empty.
        assert_eq!(read("shop:/Service:payments/checkout-api").group, "");
        // An object in no namespace says where its Application deploys to.
        let role = "acme-rbac:rbac.authorization.k8s.io/ClusterRole";
        assert_eq!(read(&format!("{role}:payments/acme-reader")).namespace, "payments");
        assert_eq!(read(&format!("{role}:/acme-reader")).namespace, "");
        let elsewhere = read("team-a_acme.web-2:apps/Deployment:shop/web").app;
        assert_eq!(
            elsewhere,
            Instance { namespace: Some("team-a".into()), name: "acme.web-2".into() }
        );
        // A part of a name has no length of its own.
        read(&format!("fake-app:apps/Deployment:shop/{}", "a".repeat(120)));
        read("fake-app:example.com/Widget:shop/web.v2");
    }

    #[test]
    fn what_argo_cd_would_not_write_is_none() {
        for mark in [
            "",
            "no-colon",
            "acme-shop:anything",
            "acme-shop:apps/Deployment",
            "acme-shop:apps/Deployment:shop/web:extra",
            "acme-shop:apps/Deployment:shop",
            ":apps/Deployment:shop/web",
            "acme-shop:apps:shop/web",
            "acme-shop:apps/Deployment/x:shop/web",
            "acme-shop:apps/Deployment:shop/web/x",
            "acme-shop:apps/Deployment:shop/../etc",
            "acme-shop:apps/Deployment:shop/..",
            "acme-shop:apps/:shop/web",
            "acme-shop:apps/Deploy-ment:shop/web",
            "acme-shop:apps/Deployment:shop/",
            "acme-shop:Apps/Deployment:shop/web",
            "acme-shop:apps/Deployment:Shop/web",
            "acme-shop:apps/Deployment:shop/Web",
            "Acme-Shop:apps/Deployment:shop/web",
            "a_b_c:apps/Deployment:shop/web",
            "_acme:apps/Deployment:shop/web",
            "acme_:apps/Deployment:shop/web",
            "acme shop:apps/Deployment:shop/web",
            "acme-shop:apps/Deployment:-shop/web",
            "acme-shop:apps/Deployment:shop/web-",
            "acme-shop:apps/Deployment:shop/web\n",
            "acme-shop\0:apps/Deployment:shop/web",
            "acme-shop:apps/Deployment:shop/w\u{7}eb",
            "acme-shöp:apps/Deployment:shop/web",
        ] {
            assert_eq!(TrackingId::of(mark), None, "{mark:?}");
        }
        let long = "a".repeat(254);
        for mark in [
            format!("{long}:apps/Deployment:shop/web"),
            format!("acme:apps/Deployment:shop/{long}"),
            format!("acme:apps/{}:shop/web", "K".repeat(64)),
            format!("acme:apps/Deployment:{}/web", "n".repeat(64)),
            format!("acme:apps/Deployment:shop/{}", ["a"; 1000].join(".")),
        ] {
            assert_eq!(TrackingId::of(&mark), None, "{mark}");
        }
        read(&format!("acme:apps/Deployment:{}/web", "n".repeat(63)));
    }

    #[test]
    fn an_application_is_never_an_option() {
        for app in [
            "--core",
            "-acme",
            "acme-",
            "team_--insecure",
            "--core_web",
            "-team_web",
            "team-_web",
            "team_web-",
            "te.am_web",
            ".acme",
            "acme.",
            "acme..web",
            "team__web",
        ] {
            assert_eq!(TrackingId::of(&format!("{app}:apps/Deployment:team/web")), None, "{app}");
            assert_eq!(Instance::of_label(app), None, "{app}");
        }
        assert_eq!(Instance::of_label("acme-shop").unwrap().name, "acme-shop");
        assert_eq!(Instance::of_label(&"a".repeat(64)), None);
    }

    #[test]
    fn a_mark_is_of_the_object_it_names() {
        let object = |group, kind, namespace, name| Identity { group, kind, namespace, name };
        let id = read("shop-api:apps/Deployment:shop/api");
        assert!(id.is_of(&object("apps", "Deployment", Some("shop"), "api")));
        for another in [
            // Its ReplicaSet has a copy.
            object("apps", "ReplicaSet", Some("shop"), "api-7d9f8c6b5"),
            object("apps", "Deployment", Some("shop-2"), "api"),
            object("extensions", "Deployment", Some("shop"), "api"),
            object("apps", "Deployment", Some("shop"), "web"),
        ] {
            assert!(!id.is_of(&another), "{another:?}");
        }
        let service = read("shop-api:/Service:shop/api");
        assert!(service.is_of(&object("", "Service", Some("shop"), "api")));
        assert!(!service.is_of(&object("apps", "Service", Some("shop"), "api")));
        let group = "rbac.authorization.k8s.io";
        let role = read(&format!("acme-rbac:{group}/ClusterRole:payments/acme-reader"));
        assert!(role.is_of(&object(group, "ClusterRole", None, "acme-reader")));
        assert!(!role.is_of(&object(group, "ClusterRole", Some("other"), "acme-reader")));
    }
}
