//! The rows the app adds beside the window's: every setting ⌘K may turn or
//! choose in place (`overterm_palette::rows`, a security setting never), and
//! every theme, used by Return.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{App, AppContext as _, Task, Window};
use overterm_palette::rank::Group;
use overterm_palette::rows::{Values, chooses_in_place, setting_rows};
use overterm_settings::schema::spec;
use overterm_settings::value::Value;

use crate::{Does, Entry, Run};

/// What sets a setting: None, back to its default.
pub type Set = Rc<dyn Fn(&'static str, Option<Value>, &mut App)>;

/// The key the theme in use is written to.
pub const THEME: &str = "appearance.theme";

/// What opens Settings at a setting.
pub type Open = Rc<dyn Fn(&'static str, &mut Window, &mut App)>;

/// A row for every setting: one ⌘K may turn or choose is done in place, and
/// opens in Settings by ⌥Return; any other — a security setting among them —
/// only opens there.
pub fn setting_entries(values: Values, set: &Set, open: &Open) -> Vec<Entry> {
    let mut entries = Vec::new();
    for row in setting_rows(values) {
        let Some(spec) = spec(row.key) else { continue };
        let key = row.key;
        let opens = open.clone();
        let opens: Run = Rc::new(move |window, cx| opens(key, window, cx));
        let does = if !row.toggles && !row.chooses {
            Does::Run(opens.clone())
        } else if row.toggles {
            let on = values(key).and_then(|it| it.as_bool()).unwrap_or(false);
            let set = set.clone();
            Does::Run(Rc::new(move |_, cx| set(key, Some(Value::Bool(!on)), cx)))
        } else {
            let now = values(key);
            let now = now.as_ref().and_then(Value::as_str).map(str::to_owned);
            let choices = chooses_in_place(spec, values).unwrap_or_default();
            Does::Choose(
                choices
                    .iter()
                    .map(|choice| {
                        let (set, value) = (set.clone(), choice.value);
                        let entry = Entry::new(
                            Group::Setting,
                            format!("{}={value}", row.id),
                            choice.label,
                            move |_, cx| set(key, Some(Value::String(value.to_owned())), cx),
                        );
                        let is_now = now.as_deref() == Some(value);
                        entry.subtitle(if is_now { "now" } else { "" })
                    })
                    .collect(),
            )
        };
        entries.push(Entry {
            group: Group::Setting,
            id: row.id,
            title: row.title.into(),
            subtitle: Some(row.subtitle),
            keywords: Some(row.keywords).filter(|it| !it.is_empty()),
            key: None,
            verb: row.verb,
            does,
            alternate: row.alternate.map(|words| (words, opens)),
            is_failed: false,
            forget: None,
        });
    }
    entries
}

/// A row for every theme, the person's folder (`user`) read beside the
/// interface: Return uses it. `now` is the one in use.
pub fn theme_entries(
    user: Option<PathBuf>,
    now: Option<String>,
    set: Set,
    cx: &mut App,
) -> Task<Vec<Entry>> {
    let read = cx.background_spawn(async move {
        let all = overterm_themes::catalog::scan(user.as_deref());
        all.into_iter().map(|it| (it.theme.name, it.source.title())).collect::<Vec<_>>()
    });
    cx.spawn(async move |_| {
        let names = read.await;
        names
            .into_iter()
            .map(|(name, source)| {
                let (set, chosen) = (set.clone(), name.clone());
                let is_now = now.as_deref() == Some(name.as_str());
                let mut entry =
                    Entry::new(Group::Theme, format!("theme.{name}"), name, move |_, cx| {
                        set(THEME, Some(Value::String(chosen.clone())), cx)
                    })
                    .subtitle(if is_now {
                        format!("{source} — in use")
                    } else {
                        source.to_owned()
                    })
                    .keywords("theme colours");
                entry.verb = Some("use it");
                entry
            })
            .collect()
    })
}
