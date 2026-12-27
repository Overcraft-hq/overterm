//! All that is known of a row, for whoever rests on it: more than a list has room
//! for, and not without end.

use std::collections::HashSet;

use crate::app::{App, Counted, MemberKey};
use crate::beside::Beside;
use crate::owner::Mark;
use crate::section::said;
use crate::summary::Judged;

/// The most bytes of one.
pub const MOST: usize = 4_096;

/// Of an object that wasn't read yet.
pub const UNREAD: &str = "Not summarised yet: what its row says.";
/// Of one that can't be.
pub const REFUSED: &str =
    "Its summary couldn't be read (forbidden, or too large): what its row says.";

/// Of an object: why it is so, its last error, and what its controller says.
pub fn of_object(judged: &Judged) -> String {
    let Judged { object, verdict } = judged;
    let first = format!("{}: {}", verdict.state, verdict.why);
    let error = object.last_error.clone().filter(|error| !verdict.why.contains(&**error));
    let conditions = object.conditions.iter().map(|condition| {
        let said = condition.said().map(|words| format!(" — {words}")).unwrap_or_default();
        format!("{}={}{said}", condition.kind, condition.status)
    });
    lines([first].into_iter().chain(error).chain(conditions))
}

/// Of an app that only marks tell of: each of its objects, and what of it isn't
/// known here.
pub fn of_app(app: &App, beside: Option<&Beside>) -> String {
    let health = &app.health;
    let first = format!("{}: {}", health.word(), health.why);
    let causes = health.causes.iter().map(|cause| {
        let detail = cause.detail.as_ref().map(|detail| format!(" — {detail}"));
        format!("{}: {}{}", cause.member, cause.why, detail.unwrap_or_default())
    });
    let more = (health.more > 0).then(|| format!("and {} more", health.more));
    let named: HashSet<&MemberKey> = health.causes.iter().map(|cause| &cause.member).collect();
    let others = app.counted().filter(|(member, _)| !named.contains(&member.key));
    let others = others.filter_map(|(member, how)| {
        let (finding, not) = match how {
            Counted::As(finding) => (finding, ""),
            Counted::ByItsRollout => return Some(format!("{}: {BY_ITS_ROLLOUT}", member.key)),
            Counted::Not if member.marks.is_health_ignored => {
                (member.finding.as_ref()?, " (not counted)")
            }
            Counted::Not | Counted::Unread => return None,
        };
        let by = if finding.is_from_row { " (from its row)" } else { "" };
        Some(format!("{}: {}{by}{not}", member.key, finding.why))
    });
    let hooks = app.hooks.iter();
    let hooks = hooks.map(|hook| format!("{}: a hook, not counted, as in Argo CD", hook.key));
    let is_probable = app.mark == Mark::AppInstance;
    let home = (app.key.app.namespace.is_none() && !is_probable)
        .then(|| format!("{}: in Argo CD's own namespace", app.key.app.name));
    let age = health.since.map(|since| format!("Age: {}", since.by));
    let elsewhere = match is_probable {
        true => "if Argo CD deploys it, those are in its Application",
        false => "those are in the Application",
    };
    let unknown = format!(
        "No sync status, repository or revision here: {elsewhere} (repo: matches nothing here)."
    );
    // How it stands comes before what may be cut.
    lines(
        [first]
            .into_iter()
            .chain(beside.and_then(|beside| beside_said(beside, app)))
            .chain(health.notes.iter().cloned())
            .chain(causes)
            .chain(more)
            .chain(others)
            .chain(hooks)
            .chain(home)
            .chain(age)
            .chain([unknown]),
    )
}

pub(crate) const BY_ITS_ROLLOUT: &str = "scaled by its Rollout";

/// `None` for one that isn't shown.
fn beside_said(beside: &Beside, app: &App) -> Option<String> {
    Some(match beside {
        Beside::Missing => "Its Application isn't in this cluster.".into(),
        Beside::Maybe(id) => {
            let place = id.as_ref().namespace.unwrap_or("another namespace");
            let id = said(id);
            format!("An Application of the same name lives in {place}: it may be {id}.")
        }
        Beside::OtherInstallation => {
            let installation = app.key.installation.as_ref()?;
            format!(
                "Installation {installation}: can't tell whether it is this cluster's Argo CD (an \
                 Application carries no installation id)."
            )
        }
        Beside::Unread => return None,
    })
}

/// What an app has in place of a source.
pub fn of_images(images: &[String]) -> String {
    const SHOWN: usize = 8;
    let more = images.len().saturating_sub(SHOWN);
    let more = if more > 0 { format!(" +{more}") } else { String::new() };
    let shown = images[..images.len().min(SHOWN)].join(", ");
    lines([format!("Images, not a repository: {shown}{more}")])
}

/// The first of them that there is room for.
pub(crate) fn lines(all: impl IntoIterator<Item = String>) -> String {
    let mut text = String::new();
    for line in all {
        if !text.is_empty() {
            text.push('\n');
        }
        text += &line;
        if text.len() > MOST {
            text.truncate(text.floor_char_boundary(MOST - '…'.len_utf8()));
            text.push('…');
            break;
        }
    }
    text
}
