//! Findings that a person accepted: a check on one object, or on all of a namespace. They
//! leave the rows and the counts, and it is said how many they are.
//!
//! Names and a code, never a word of what was read. The file is the shipped app's too.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::report::Report;
use super::{Check, Finding};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Whose {
    Object,
    Namespace,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Ignored {
    pub context: String,
    /// `K101`.
    pub code: String,
    pub scope: Whose,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(flatten)]
    others: Map<String, Value>,
}

impl Ignored {
    pub fn object(finding: &Finding, context: &str) -> Self {
        Self {
            context: context.to_owned(),
            code: finding.check.code().to_owned(),
            scope: Whose::Object,
            namespace: finding.about.namespace.clone(),
            kind: Some(finding.about.kind.clone()),
            name: Some(finding.about.name.clone()),
            others: Map::new(),
        }
    }

    /// `None`: it is about something in no namespace.
    pub fn namespace(finding: &Finding, context: &str) -> Option<Self> {
        let object = Self::object(finding, context);
        object.namespace.as_ref()?;
        Some(Self { scope: Whose::Namespace, kind: None, name: None, ..object })
    }

    pub fn hides(&self, finding: &Finding, context: &str) -> bool {
        let about = &finding.about;
        let is_there = self.context == context
            && self.code == finding.check.code()
            && self.namespace == about.namespace;
        let is_it =
            || self.kind.as_ref() == Some(&about.kind) && self.name.as_ref() == Some(&about.name);
        is_there && (self.scope == Whose::Namespace || is_it())
    }

    /// `K101 (No requests) for deployment/web in shop`.
    pub fn said(&self) -> String {
        let check = Check::of(&self.code).map(|it| format!(" ({})", it.title()));
        let what = format!("{}{}", self.code, check.unwrap_or_default());
        let namespace = self.namespace.as_deref().unwrap_or_default();
        if self.scope == Whose::Namespace {
            return format!("{what} in namespace {namespace}");
        }
        let kind = self.kind.as_deref().unwrap_or_default().to_lowercase();
        let place = if namespace.is_empty() { String::new() } else { format!(" in {namespace}") };
        format!("{what} for {kind}/{}{place}", self.name.as_deref().unwrap_or_default())
    }
}

/// What shows of `findings`, and what doesn't.
pub fn split(
    findings: Vec<Finding>,
    rules: &[Ignored],
    context: &str,
) -> (Vec<Finding>, Vec<Finding>) {
    let rules: Vec<_> = rules.iter().filter(|it| it.context == context).collect();
    findings.into_iter().partition(|finding| !rules.iter().any(|it| it.hides(finding, context)))
}

/// Those that hide one of `hidden`.
pub fn hiding<'a>(hidden: &[Finding], rules: &'a [Ignored], context: &str) -> Vec<&'a Ignored> {
    rules.iter().filter(|it| hidden.iter().any(|finding| it.hides(finding, context))).collect()
}

impl Report {
    /// As it shows. What was looked at, and what passed, is as it was read.
    pub fn without(mut self, rules: &[Ignored], context: &str) -> (Self, Vec<Finding>) {
        let (shown, hidden) = split(self.findings, rules, context);
        self.findings = shown;
        (self, hidden)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::Link;

    fn finding(check: Check, namespace: Option<&str>, name: &str) -> Finding {
        Finding::new(check, &Link::new("apps/v1", "Deployment", namespace, name), "It is so.")
    }

    #[test]
    fn a_finding_that_was_accepted_is_apart() {
        let check = Check::SyncFailed;
        let (a, b) = (finding(check, Some("shop"), "a"), finding(check, Some("shop"), "b"));
        let other = finding(Check::Drifted, Some("shop"), "a");
        let all = vec![a.clone(), b.clone(), other.clone()];
        let object = Ignored::object(&a, "dev");
        let (shown, hidden) = split(all.clone(), std::slice::from_ref(&object), "dev");
        assert_eq!((shown.len(), hidden.len()), (2, 1));
        let whole = Ignored::namespace(&a, "dev").unwrap();
        let (shown, hidden) = split(all.clone(), std::slice::from_ref(&whole), "dev");
        assert_eq!(shown, [other]);
        let rules = [object.clone(), whole.clone()];
        assert_eq!(hiding(&hidden, &rules, "dev").len(), 2);
        // Another context's says nothing here.
        assert_eq!(split(all, std::slice::from_ref(&whole), "prod").0.len(), 3);
        assert!(Ignored::namespace(&finding(check, None, "node"), "dev").is_none());
        let code = check.code();
        assert!(object.said().starts_with(code) && object.said().ends_with("deployment/a in shop"));
        assert!(whole.said().ends_with("in namespace shop"));
    }

    #[test]
    fn it_is_kept_as_the_shipped_app_does() {
        let text = r#"{"code":"K101","context":"dev","kind":"Deployment","name":"web",
            "namespace":"shop","scope":"object","since":7}"#;
        let kept: Ignored = serde_json::from_str(text).unwrap();
        assert_eq!(kept.name.as_deref(), Some("web"));
        let (a, b): (Value, Value) =
            (serde_json::to_value(&kept).unwrap(), serde_json::from_str(text).unwrap());
        assert_eq!(a, b);
    }
}
