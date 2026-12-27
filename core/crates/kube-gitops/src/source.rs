//! Where an object's manifests come from, and where they go.

use std::fmt;

use crate::repository::Repository;

/// One source: a place in a repository, or a chart.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Source {
    /// Without what signs in to it. Empty where the object names another one that
    /// has it: a Kustomization its GitRepository.
    pub url: String,
    pub path: Option<String>,
    pub chart: Option<String>,
    pub target_revision: Option<String>,
    /// Values for the other sources, which call it by this name.
    pub values_for: Option<String>,
}

impl Source {
    /// `None` for a chart's: those come from no git repository.
    pub fn repository(&self) -> Option<Repository> {
        self.chart.is_none().then(|| Repository::of(&self.url)).flatten()
    }
}

/// `acme/shop apps/web @main`, `api@1.4.2`.
impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if let Some(chart) = &self.chart {
            return match &self.target_revision {
                Some(revision) => write!(f, "{chart}@{revision}"),
                None => f.write_str(chart),
            };
        }
        let repository = self.repository();
        let place = repository.as_ref().map_or(&*self.url, Repository::path);
        let revision = self.target_revision.as_ref().map(|revision| format!("@{revision}"));
        let words = [Some(place), self.path.as_deref(), revision.as_deref()];
        let words: Vec<&str> =
            words.into_iter().flatten().filter(|word| !word.is_empty()).collect();
        f.write_str(&words.join(" "))
    }
}

/// Whether Argo CD deploys to the cluster it is in, which is also what it does
/// where nothing is said.
pub(crate) fn is_own_cluster(server: Option<&str>, name: Option<&str>) -> bool {
    match (server, name) {
        (Some(server), _) => server == "https://kubernetes.default.svc",
        (None, Some(name)) => name == "in-cluster",
        (None, None) => true,
    }
}

/// The namespace in the id of an object Flux applied:
/// `<namespace>_<name>_<group>_<kind>`. No name has a `_`.
pub(crate) fn inventory_namespace(id: &str) -> Option<&str> {
    let mut parts = id.split('_');
    let all = [parts.next()?, parts.next()?, parts.next()?, parts.next()?];
    let is_one = parts.next().is_none() && !all[1].is_empty() && !all[3].is_empty();
    Some(all[0]).filter(|namespace| is_one && !namespace.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_in_words() {
        let git = Source {
            url: "https://git.acme.example/acme/shop.git".into(),
            path: Some("apps/web".into()),
            target_revision: Some("main".into()),
            ..Default::default()
        };
        assert_eq!(git.to_string(), "acme/shop apps/web @main");
        let chart = Source {
            url: "oci://ghcr.io/acme/charts".into(),
            chart: Some("api".into()),
            target_revision: Some("1.4.2".into()),
            ..Default::default()
        };
        assert_eq!((chart.to_string(), chart.repository()), ("api@1.4.2".into(), None));
        let helm = Source { url: "https://charts.acme.example/acme/web".into(), ..chart };
        assert_eq!(helm.repository(), None, "charts are in no git repository");
        let bucket = Source { url: "s3://acme/x".into(), ..Default::default() };
        assert_eq!(bucket.to_string(), "s3://acme/x");
        let path = Source { path: Some("./apps".into()), ..Default::default() };
        assert_eq!(path.to_string(), "./apps");
    }

    #[test]
    fn argo_cds_own_cluster() {
        let here = "https://kubernetes.default.svc";
        assert!(is_own_cluster(None, None) && is_own_cluster(None, Some("in-cluster")));
        assert!(is_own_cluster(Some(here), Some("whatever")));
        assert!(!is_own_cluster(Some("https://kube.acme.example:6443"), Some("in-cluster")));
        assert!(!is_own_cluster(None, Some("acme-edge")));
    }

    #[test]
    fn the_namespace_of_what_flux_applied() {
        assert_eq!(inventory_namespace("shop_shop-api_apps_Deployment"), Some("shop"));
        assert_eq!(inventory_namespace("shop_shop-api__Service"), Some("shop"));
        for id in
            ["_acme-reader_rbac.authorization.k8s.io_ClusterRole", "", "a_b_c", "a_b_c_d_e", "a___"]
        {
            assert_eq!(inventory_namespace(id), None, "{id}");
        }
    }
}
