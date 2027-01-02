//! What an agent is told that is to write into a checkout what a cluster's numbers suggest, or
//! to mend there what a check found: the values, and the files that name the object. The files go by their names alone. The
//! agent is in the checkout and reads them there; what stands in them may be anything, and
//! not all of it is for a sheet.

use std::path::Path;

use crate::brief::{Brief, Part};
use crate::manifests::{Manifests, Named};
use crate::plain::plain;

/// So many files are named: a base, and those that change it.
const FILES: usize = 5;

/// What is to be written, and where.
#[derive(Clone, Copy, Debug)]
pub struct Suggested<'a> {
    /// The workload, in the namespace that it is in.
    pub object: &'a Named,
    /// Each container's `resources`, as YAML.
    pub values: &'a str,
    /// What they are by, a line for each container.
    pub reasons: &'a str,
    /// Which cluster it is in, and what may be done there, in words.
    pub place: &'a str,
    pub top: &'a Path,
    pub manifests: &'a Manifests,
    /// The namespace that the checkout goes to.
    pub home: &'a str,
}

/// What a check found, to be mended where the object is written.
#[derive(Clone, Copy, Debug)]
pub struct Fix<'a> {
    pub object: &'a Named,
    /// `K101`.
    pub code: &'a str,
    /// What was found.
    pub sentence: &'a str,
    /// What would mend it.
    pub how: &'a str,
    pub place: &'a str,
    pub top: &'a Path,
    pub manifests: &'a Manifests,
    pub home: &'a str,
}

/// The files that name it, a line for each. The error says why there is nobody to tell: none
/// does.
fn files(
    object: &Named,
    top: &Path,
    manifests: &Manifests,
    home: &str,
) -> Result<Vec<String>, String> {
    let files = manifests.naming(object, home);
    let top = plain(&top.to_string_lossy()).into_owned();
    if files.is_empty() {
        let unread = manifests.unread();
        let unread =
            if unread.is_empty() { String::new() } else { format!(" ({})", unread.join("; ")) };
        return Err(format!("No manifest that git has in {top} names {object}{unread}."));
    }
    let named: Vec<_> = files.iter().take(FILES).map(|it| format!("- {}", plain(it))).collect();
    let mut lines =
        vec![format!("The files of the checkout {top} that name it:"), named.join("\n")];
    if files.len() > FILES {
        lines.push(format!("And {} more.", files.len() - FILES));
    }
    if files.len() > 1 {
        lines.push(
            "Several name it (a base and what changes it, perhaps): change the one that should \
             carry it."
                .into(),
        );
    }
    Ok(lines)
}

const THERE: &str = "A value that comes from elsewhere (Helm's values, a kustomize patch) is \
                     changed where it is set. Leave the change uncommitted, for somebody to review.";
const NEVER: &str = "Never apply it to the cluster: no kubectl apply, edit, patch, set or scale, no \
                     helm install or upgrade, no argocd or flux sync. It gets there the way this \
                     repository is deployed.";

impl Suggested<'_> {
    /// The error says why there is nobody to tell: no file names it.
    pub fn brief(&self) -> Result<Brief, String> {
        let Self { object, place, .. } = self;
        let mut lines = vec![format!("{object}, in {place}.")];
        lines.extend(files(object, self.top, self.manifests, self.home)?);
        lines.push(format!(
            "Set each container's resources to the values below, in the file's own style, and \
             leave whatever else stands there. {THERE}"
        ));
        lines.push(NEVER.into());
        let part = |title, text: &str| Part { title, text: text.trim_end().into() };
        Ok(Brief {
            question: format!(
                "Write the suggested requests and limits of {object} into this checkout's \
                 manifests, not into the cluster."
            ),
            subject: format!("{object}, its sizing"),
            text: lines.join("\n"),
            parts: vec![
                part("the values", self.values),
                part("what they are by, seven days of usage", self.reasons),
            ],
        })
    }
}

impl Fix<'_> {
    pub fn brief(&self) -> Result<Brief, String> {
        let Self { object, code, place, .. } = self;
        let mut lines = vec![
            format!("{object}, in {place}."),
            format!("{code}: {}.", plain(self.sentence).trim_end_matches('.')),
        ];
        lines.extend(files(object, self.top, self.manifests, self.home)?);
        lines.push(format!("{} Change only what this needs. {THERE}", self.how));
        lines.push(NEVER.into());
        Ok(Brief {
            question: format!(
                "Fix {code} of {object} in this checkout's manifests, not in the cluster."
            ),
            subject: format!("{object}, {code}"),
            text: lines.join("\n"),
            parts: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifests::Limits;

    const DEPLOYMENT: &str = "apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: cart\n";

    fn told(files: &[(&str, &str)]) -> Result<Brief, String> {
        let folder = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let path = folder.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let paths = files.iter().map(|it| it.0);
        let manifests = Manifests::read(folder.path(), paths, Limits::default());
        let object = Named {
            group: "apps".into(),
            kind: "Deployment".into(),
            namespace: Some("shop".into()),
            name: "cart".into(),
        };
        Suggested {
            object: &object,
            values: "containers:\n  - name: app\n",
            reasons: "app: CPU p95 120m",
            place: "context dev",
            top: Path::new("/work/fleet"),
            manifests: &manifests,
            home: "shop",
        }
        .brief()
    }

    #[test]
    fn the_files_that_name_it_are_named_and_not_quoted() {
        let secret = "          env: [{ name: TOKEN, value: hunter2 }]\n";
        let mut api = DEPLOYMENT.to_owned() + "spec:\n  template:\n    spec:\n      containers:\n";
        api += &format!("        - name: app\n{secret}");
        let there = DEPLOYMENT.to_owned() + "  namespace: shop\n";
        let elsewhere = DEPLOYMENT.to_owned() + "  namespace: payments\n";
        let brief = told(&[
            ("base/cart.yaml", &api),
            ("dev/cart.yaml", &there),
            ("payments/cart.yaml", &elsewhere),
        ])
        .unwrap();
        assert_eq!(brief.subject, "Deployment shop/cart, its sizing");
        assert!(brief.text.contains("- base/cart.yaml\n- dev/cart.yaml\nSeveral name it"));
        assert!(!brief.text.contains("payments"), "{}", brief.text);
        assert!(brief.text.contains("Never apply it to the cluster"));
        assert_eq!(brief.parts[0].text, "containers:\n  - name: app");
        assert!(!format!("{brief:?}").contains("hunter2"));
    }

    #[test]
    fn what_was_found_is_mended_in_the_file() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("cart.yaml"), DEPLOYMENT).unwrap();
        let manifests =
            Manifests::read(folder.path(), ["cart.yaml"].into_iter(), Limits::default());
        let of = |namespace: &str| Named {
            group: "apps".into(),
            kind: "Deployment".into(),
            namespace: Some(namespace.into()),
            name: "cart".into(),
        };
        let told = |object: &Named| {
            Fix {
                object,
                code: "K101",
                sentence: "container app has no readiness probe",
                how: "Add a readinessProbe.",
                place: "context dev",
                top: Path::new("/work/fleet"),
                manifests: &manifests,
                home: "shop",
            }
            .brief()
        };
        let brief = told(&of("shop")).unwrap();
        assert!(brief.text.contains("K101: container app has no readiness probe.\nThe files"));
        assert!(brief.text.contains("- cart.yaml\nAdd a readinessProbe."), "{}", brief.text);
        assert!(brief.text.contains("Never apply it to the cluster"));
        assert!(told(&of("payments")).is_err());
    }

    #[test]
    fn where_none_names_it_it_says_what_wasnt_compared() {
        let template = "kind: Deployment\nmetadata:\n  name: {{ .Values.name }}\n";
        let why = told(&[("charts/cart/templates/cart.yaml", template)]).unwrap_err();
        assert_eq!(
            why,
            "No manifest that git has in /work/fleet names Deployment shop/cart (1 Helm template \
             not rendered)."
        );
    }
}
