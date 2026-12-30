//! A section's Reset Section… (Swift's `SettingsPageModel`, SET-G7): which
//! sections offer it, what it takes back, what it leaves and what it asks.
//! `Tests/Answers/settings/section-reset*` holds it to the Swift app.

use crate::schema::{Section, Spec, in_section};

/// Whether a section's header offers Reset Section…: those drawn as rows of
/// settings. Keyboard Shortcuts has its own Reset All, Themes picks through
/// its gallery (and Back), About's are a few switches.
pub fn offered(section: Section) -> bool {
    !matches!(section, Section::Shortcuts | Section::Themes | Section::About)
}

/// The settings Reset takes back — `is_set` says which the file sets or are
/// held — in the section's order. Never a security setting: its default may
/// turn an agent's access back on, so it is changed only one at a time.
pub fn resettable(section: Section, is_set: impl Fn(&str) -> bool) -> Vec<&'static Spec> {
    in_section(section).filter(|spec| !spec.held && is_set(spec.key)).collect()
}

/// The section's security settings the file sets, or held: what Reset leaves
/// as they are, named in its question.
pub fn kept(section: Section, is_set: impl Fn(&str) -> bool) -> Vec<&'static Spec> {
    in_section(section).filter(|spec| spec.held && is_set(spec.key)).collect()
}

/// What Reset Section… asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    pub detail: String,
}

/// The question: the section, then every setting it takes back by title and
/// key, so nothing goes unnamed — and the security settings it leaves, with
/// why. Each a `(title, key)`.
pub fn question(section: &str, settings: &[(&str, &str)], kept: &[(&str, &str)]) -> Question {
    let count = match settings.len() {
        1 => "This setting goes".to_owned(),
        many => format!("These {many} settings go"),
    };
    let named = |all: &[(&str, &str)]| {
        all.iter().map(|(title, key)| format!("• {title} ({key})")).collect::<Vec<_>>().join("\n")
    };
    let mut detail = format!(
        "{count} back to the default, taken out of settings.json; the file's other lines and \
         comments stay.\n\n{}",
        named(settings)
    );
    if !kept.is_empty() {
        detail.push_str(
            "\n\nLeft as they are — security settings, whose defaults can let agents in again; \
             change each on its own:\n",
        );
        detail.push_str(&named(kept));
    }
    Question { title: format!("Reset {section} to Its Defaults?"), detail }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_security_setting_is_left_and_named() {
        let all = |_: &str| true;
        let reset = resettable(Section::Database, all);
        let left = kept(Section::Database, all);
        assert!(!reset.is_empty() && !left.is_empty());
        assert!(reset.iter().all(|it| !it.held) && left.iter().all(|it| it.held));
        let pairs = |all: &[&Spec]| all.iter().map(|it| (it.title, it.key)).collect::<Vec<_>>();
        let asked = question("Database", &pairs(&reset), &pairs(&left));
        assert_eq!(asked.title, "Reset Database to Its Defaults?");
        assert!(asked.detail.contains("Left as they are"));
        assert!(asked.detail.contains(left[0].key));
    }

    #[test]
    fn one_setting_is_said_as_one() {
        let asked = question("General", &[("Close asks", "general.confirmClose")], &[]);
        assert!(asked.detail.starts_with("This setting goes back"));
        assert!(asked.detail.ends_with("• Close asks (general.confirmClose)"));
        assert!(!offered(Section::Shortcuts) && offered(Section::General));
    }
}
