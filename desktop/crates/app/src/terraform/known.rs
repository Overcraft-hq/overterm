//! What the settings say for Terraform's panel, and that it hears of others.

use std::collections::BTreeMap;

use gpui::{App, Entity};
use overterm_settings::value::Value;
use overterm_terminal::Launch;
use overterm_terraform::marked::{Marked, Set};
use overterm_terraform_view::{Known, Terraform};

use super::program;
use crate::settings::{self, Changed, MARKS, Marks, Settings};

const OWN: [&str; 2] = ["terraform.enabled", "terraform.path"];

/// The app's one, for every window.
pub fn terraform(launch: &Launch, settings: &Entity<Settings>, cx: &mut App) -> Entity<Terraform> {
    let platform = &launch.platform;
    let known = read(settings.read(cx));
    let made = Terraform::new(platform, &launch.processes, &platform.environment(), known, cx);
    let own = made.downgrade();
    cx.subscribe(settings, move |settings, Changed(keys), cx| {
        if OWN.iter().chain(&MARKS).any(|it| keys.contains(it)) {
            let known = read(settings.read(cx));
            let _ = own.update(cx, |it, cx| it.set(known, cx));
        }
    })
    .detach();
    made
}

fn read(settings: &Settings) -> Known {
    Known {
        is_on: settings.is_on("terraform.enabled"),
        marked: match settings.marks() {
            Marks::NotRead => None,
            Marks::Read(marked) => Some(marks(marked)),
        },
        program: program(settings),
    }
}

/// As Terraform's part takes it.
fn marks(marked: settings::Marked) -> Marked {
    let entries = |value| match value {
        Value::Entries(entries) => entries,
        _ => BTreeMap::new(),
    };
    let is_production = |fields: &BTreeMap<String, Value>| {
        let class = fields.get("class").and_then(Value::as_str);
        class.is_some_and(|it| it.trim() == "production")
    };
    let root = |(path, fields): (String, BTreeMap<String, Value>)| {
        let is_writable = fields.get("writable").and_then(Value::as_bool);
        (path, Set { is_production: is_production(&fields), is_writable })
    };
    let contexts = entries(marked.contexts).into_iter();
    Marked::new(
        entries(marked.roots).into_iter().map(root),
        &marked.production_pattern,
        marked.production_accounts,
        contexts.filter(|(_, fields)| is_production(fields)).map(|(name, _)| name),
    )
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::editing::Editing;

    #[gpui::test]
    fn the_persons_marks_reach_the_panel(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        const MARKED: &str = r#"{
            "terraform.roots": {
                "envs/live": { "class": "production" },
                "envs/dev": { "class": "remote", "writable": false }
            },
            "terraform.productionAccounts": ["123456789012"],
            "kubernetes.contexts": {
                "acme": { "class": "production" }, "lab": { "class": "local" }
            }
        }"#;
        let of = |text: &'static str, cx: &mut TestAppContext| {
            let editing = cx.update(|cx| Editing::isolated_with(Some(text), cx));
            editing.settings.read_with(cx, |it, _| read(it))
        };
        let known = of(MARKED, cx);
        let marked = known.marked.expect("they are read");
        use overterm_terraform::marked::By;
        for (by, stands) in [
            (By::Root("envs/live".into()), true),
            (By::Root("envs/dev".into()), false),
            (By::Account("123456789012".into()), true),
            (By::Context("acme".into()), true),
            (By::Context("lab".into()), false),
        ] {
            assert_eq!(marked.stands(&by), stands, "{by:?}");
        }
        assert!(known.is_on && known.program.is_none());
        let none = of("{}", cx).marked.expect("nothing is a word too");
        assert!(none.is_nothing());
        assert!(!of(r#"{ "terraform.enabled": false }"#, cx).is_on);
    }

    #[gpui::test]
    fn a_change_is_heard_of(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let marked = r#"{ "terraform.productionPattern": "live" }"#;
        let editing = cx.update(|cx| Editing::isolated_with(Some(marked), cx));
        let is_known = |cx: &mut TestAppContext| {
            let known = editing.terraform.read_with(cx, |it, _| it.knows());
            known.is_on && !known.marked.unwrap().is_nothing()
        };
        assert!(is_known(cx));
        for (key, is_heard) in
            OWN.map(|it| (it, true)).into_iter().chain([("editor.tabSize", false)])
        {
            let nothing = Known { marked: Some(Marked::default()), ..Known::default() };
            editing.terraform.update(cx, |it, cx| it.set(nothing, cx));
            editing.settings.update(cx, |_, cx| cx.emit(Changed([key].into())));
            cx.run_until_parked();
            assert_eq!(is_known(cx), is_heard, "{key}");
        }
        for key in MARKS {
            editing.terraform.update(cx, |it, cx| it.set(Known::default(), cx));
            editing.settings.update(cx, |_, cx| cx.emit(Changed([key].into())));
            cx.run_until_parked();
            assert!(is_known(cx), "{key}");
        }
    }
}
