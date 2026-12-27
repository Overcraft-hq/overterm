use overterm_layout::{SavedTab, Session};
use serde_json::Value;

/// What the shipped app has open, to be opened here too.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tabs {
    /// A session for each window, in their order.
    pub windows: Vec<Session>,
    /// Tabs that aren't among them: each was pinned to a cluster, and a plain
    /// shell in its place would talk to another one under its name.
    pub left_out: usize,
}

impl Tabs {
    /// None when it isn't a session. A tab's shell begins anew in its folder: an
    /// agent's too, as two apps that go on with one conversation write over each
    /// other. What was printed stays where it is.
    pub fn of(session: &[u8]) -> Option<Self> {
        let mut session: Value = serde_json::from_slice(session).ok()?;
        let mut left_out = drop_pinned(&mut session)?;
        if let Some(others) = session.get_mut("otherWindows").and_then(Value::as_array_mut) {
            left_out += others.iter_mut().filter_map(drop_pinned).sum::<usize>();
        }
        forget(&mut session);
        let session: Session = serde_json::from_value(session).ok()?;
        let windows = session.windows().into_iter().filter(Session::opens_any).collect();
        Some(Self { windows, left_out })
    }

    /// For the corner, before they are opened or in place of that.
    pub fn says(&self) -> String {
        let comes = |window: &Session| {
            let group =
                |it: &SavedTab| window.groups.get(it.group?).map(|it| it.restores_on_launch);
            window.tabs.iter().filter(|it| group(it).unwrap_or(true)).count()
        };
        let count: usize = self.windows.iter().map(comes).sum();
        let tabs = |count: usize| if count == 1 { "1 tab".into() } else { format!("{count} tabs") };
        let opened = match count {
            0 => "Overterm has no tab to open here.".to_owned(),
            _ => format!("Opened Overterm's {} here, each with a new shell.", tabs(count)),
        };
        match self.left_out {
            0 => opened,
            1 => format!("{opened} 1 tab of a cluster stays there."),
            left => format!("{opened} {} of clusters stay there.", tabs(left)),
        }
    }
}

/// The names of what was printed: files in the shipped app's folder, by names
/// that say nothing in this one. And its agents, which go on there.
fn forget(session: &mut Value) {
    match session {
        Value::Object(fields) => {
            fields.retain(|name, _| {
                name != "scrollback" && name != "scrollbackSavedAt" && name != "paneAgents"
            });
            fields.values_mut().for_each(forget);
        }
        Value::Array(all) => all.iter_mut().for_each(forget),
        _ => {}
    }
}

/// Drops those that are pinned to a cluster: how many there were, in one window. The one in front is the same after.
fn drop_pinned(window: &mut Value) -> Option<usize> {
    let window = window.as_object_mut()?;
    let front = window.get("selectedIndex").and_then(Value::as_u64);
    let tabs = window.get_mut("tabs")?.as_array_mut()?;
    let is_pinned = |tab: &Value| {
        let panes = tab.get("paneKubeContexts").and_then(Value::as_array);
        let is_set = |it: &Value| !it.is_null();
        tab.get("kubeContext").is_some_and(is_set) || panes.is_some_and(|it| it.iter().any(is_set))
    };
    let pinned: Vec<bool> = tabs.iter().map(is_pinned).collect();
    let mut each = pinned.iter();
    tabs.retain(|_| !each.next().is_some_and(|it| *it));
    let last = tabs.len().checked_sub(1);
    let front = front.and_then(|it| usize::try_from(it).ok()).zip(last).map(|(front, last)| {
        let before = pinned.iter().take(front).filter(|it| **it).count();
        (front - before).min(last)
    });
    window.insert("selectedIndex".to_owned(), front.into());
    Some(pinned.iter().filter(|it| **it).count())
}
