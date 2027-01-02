//! What the settings say for Terraform's panel, and that it hears of others.

use std::sync::Arc;

use gpui::{App, Entity};
use overterm_terminal::Launch;
use overterm_terraform_view::{Known, Terraform};

use super::{Terraforms, program};
use crate::settings::{Changed, MARKS, Marks, Settings};

const OWN: [&str; 2] = ["terraform.enabled", "terraform.path"];

/// The app's one, for every window, over the runs and the session that the app has of them.
pub fn terraform(
    launch: &Launch,
    settings: &Entity<Settings>,
    terraforms: &Entity<Terraforms>,
    cx: &mut App,
) -> Entity<Terraform> {
    let platform = &launch.platform;
    let (runs, session) = {
        let own = terraforms.read(cx);
        (own.runs().clone(), own.session().clone())
    };
    let known = read(settings.read(cx));
    let system = overterm_activity::system::here();
    let looks = Arc::new(move || overterm_activity::terraform::running(&system));
    let made = Terraform::new(platform, &launch.processes, runs, session, known, looks, cx);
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
            Marks::Read(marked) => Some(marked.of_roots()),
        },
        readable: settings.readable_marks().of_roots(),
        program: program(settings),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui::TestAppContext;
    use overterm_terraform::disk::Root;
    use overterm_terraform::marked::{About, Files, Marked};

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

    /// Whatever else can't be read: a root that the person has closed stays closed, and no
    /// other is opened by it.
    #[gpui::test]
    fn a_closed_root_stays_closed_beside_a_mark_that_cant_be_read(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let roots = |odd: &str| {
            let roots = r#""envs/dev": { "writable": false }, "envs/lab": { "writable": true }"#;
            format!(r#"{{ "terraform.roots": {{ {roots}{odd} }} "#)
        };
        for text in [
            roots("") + r#", "terraform.productionPattern": "prod(?!uct)" }"#,
            roots("") + r#", "terraform.productionAccounts": ["12"] }"#,
            roots("") + r#", "kubernetes.contexts": { "acme": { "class": "prod" } } }"#,
            roots(r#", "envs/live": { "class": "prod" }"#) + "}",
            roots(r#", "envs/live": { "writable": "no" }"#) + "}",
        ] {
            let editing = cx.update(|cx| Editing::isolated_with(Some(&text), cx));
            assert_eq!(editing.settings.read_with(cx, |it, _| it.marks()), Marks::NotRead);
            let judge = editing.terraform.read_with(cx, |it, _| it.judge().clone());
            assert!(judge.marked().is_none(), "{text}");
            let empty = Root::default();
            let mark = |root| {
                let about = About {
                    checkout: Path::new("/nowhere"),
                    root,
                    workspace: None,
                    files: Files::Of(&empty),
                    var_files: &[],
                    profile: None,
                    is_terragrunts: false,
                    states: &[],
                };
                judge.judge(&about).mark()
            };
            for (root, is_writable) in
                [("envs/dev", Some(false)), ("envs/lab", None), ("envs/live", None)]
            {
                let mark = mark(root);
                assert!(mark.is_production && mark.is_not_known, "{root}: {text}");
                assert_eq!(mark.is_writable, is_writable, "{root}: {text}");
            }
        }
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
