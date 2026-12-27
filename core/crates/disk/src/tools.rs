//! What an agent may ask of Disk, over the server that Overterm runs for
//! agents: how much room there is when a build failed for want of it, what of
//! its own checkout a build or an install brings back, how large its
//! repository's worktrees are. All of it reads. One asks the person to move
//! folders of its own checkout to the trash; none deletes or cleans.
//!
//! An answer has paths from the checkout on and names alone of the others,
//! never a path of the computer, a tool's cache or another agent's files.
//!
//! The server, its token for each pane and the settings aren't here.

use std::path::{Component, Path};

use serde_json::{Value, json};

use crate::system::Os;
use crate::text;

mod answers;
mod asking;
mod trash;

pub use answers::Answer;
pub use asking::{Agents, Caller, Windows};
pub use trash::Asked;

/// One call, its arguments read and checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// For [`Agents::answer`].
    Read(About),
    /// Folders of the caller's checkout, from there on. The person is asked
    /// first: [`Agents::ask_to_move`].
    Move(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum About {
    Room,
    Checkout {
        /// Only what is inside this folder; empty: all.
        inside: String,
        limit: usize,
    },
    Worktrees,
}

impl Request {
    /// The most folders in an answer.
    pub const MOST: usize = 100;
    const USUAL: usize = 20;
    /// The most folders that one question is about.
    pub const MOVED: usize = 10;

    /// Is a tool of this name one of these?
    pub fn is_named(name: &str) -> bool {
        name.starts_with("disk_")
    }

    /// A value that isn't known is refused, never guessed at. The error is
    /// for the agent.
    pub fn read(name: &str, arguments: &Value) -> Result<Self, String> {
        let argument = |key: &str| arguments.get(key).filter(|value| !value.is_null());
        Ok(match name {
            "disk_free" => Self::Read(About::Room),
            "disk_worktrees" => Self::Read(About::Worktrees),
            "disk_checkout" => {
                let inside = argument("path").map(|path| path.as_str().and_then(from_top));
                let inside = inside.unwrap_or(Some(String::new())).ok_or(
                    "path is a folder inside your checkout, relative to it — never .., ~ or a \
                     folder outside it.",
                )?;
                let most = Self::MOST;
                let limit = argument("limit").map(|limit| {
                    let limit = limit.as_u64().and_then(|limit| usize::try_from(limit).ok());
                    limit.filter(|limit| (1..=most).contains(limit))
                });
                let limit = limit
                    .unwrap_or(Some(Self::USUAL))
                    .ok_or_else(|| format!("limit is a whole number from 1 to {most}."))?;
                Self::Read(About::Checkout { inside, limit })
            }
            "disk_trash" => Self::Move(folders(argument("paths"))?),
            _ => {
                return Err(format!(
                    "Unknown tool: {name}. Disk’s tools read, and disk_trash asks to move build \
                     output to the {}.",
                    Os::HERE.trash()
                ));
            }
        })
    }
}

fn folders(given: Option<&Value>) -> Result<Vec<String>, String> {
    let most = Request::MOVED;
    let given = given.and_then(Value::as_array).filter(|all| (1..=most).contains(&all.len()));
    let given = given.ok_or_else(|| {
        format!("paths is a list of 1 to {most} folders relative to your checkout.")
    })?;
    let mut folders: Vec<String> = Vec::new();
    for one in given {
        let path = one.as_str().and_then(from_top).filter(|path| !path.is_empty()).ok_or(
            "Each path is a folder inside your checkout, relative to it — never .., ~, the \
             checkout itself or a folder outside it.",
        )?;
        if path.contains(text::is_hidden) {
            return Err(format!(
                "“{}” has a control or direction character in its name: Overterm doesn’t ask \
                 about such a folder. Nothing was moved.",
                text::shown(&path)
            ));
        }
        if !folders.contains(&path) {
            folders.push(path);
        }
    }
    Ok(folders)
}

/// A folder as an agent names it, from its checkout on: `./web/`, `/web` and
/// `web` are the same. `None`: it leads out.
fn from_top(path: &str) -> Option<String> {
    let path = path.trim();
    if path.starts_with('~') {
        return None;
    }
    let mut names = Vec::new();
    for part in Path::new(path.trim_start_matches('/')).components() {
        match part {
            Component::Normal(name) => names.push(name.to_str()?),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(names.join("/"))
}

/// What the server lists. `may_move`: this system's
/// [`Cleaner`](crate::cleaner::Cleaner) isn't off.
pub fn list(may_move: bool) -> Vec<Value> {
    let trash = Os::HERE.trash();
    let tool = |name: &str, description: String, properties: Value, required: &[&str]| {
        json!({
            "name": name,
            "description": description,
            "inputSchema": {"type": "object", "properties": properties, "required": required},
        })
    };
    let mut tools = vec![
        tool(
            "disk_free",
            "How much room the volume your checkout is on has: available, total, about how much is \
             purgeable, whether it is under the low-space line, and whether a command in your tab \
             failed for want of space."
                .to_owned(),
            json!({}),
            &[],
        ),
        tool(
            "disk_checkout",
            "What takes space in your own checkout, by class — Build output (a build makes it \
             again), Dependencies (an install downloads them again), Cache, Source and git, Other \
             — each folder largest first, paths relative to your checkout, with what removing it \
             frees. Read only."
                .to_owned(),
            json!({
                "path": {
                    "type": "string",
                    "description":
                        "A folder inside your checkout, relative to it: only what is inside it.",
                },
                "limit": {
                    "type": "integer",
                    "description": "At most this many folders, up to 100 (20 by default).",
                },
            }),
            &[],
        ),
        tool(
            "disk_worktrees",
            "Your repository’s worktrees by name: size, what removing each frees, when it was last \
             used, merged or not, whether a tab is open in it. Names and totals only — no folder \
             of another checkout."
                .to_owned(),
            json!({}),
            &[],
        ),
    ];
    if may_move {
        tools.push(tool(
            "disk_trash",
            format!(
                "Ask the person to move folders of your own checkout to the {trash} — Build output \
                 Disk recognised by a rule (disk_checkout lists them); Dependencies only when no \
                 tab is open in the checkout and it isn’t marked as production, which is rare \
                 (with your own tab open, the person moves them on the Disk page). Never a \
                 permanent delete. Each folder goes through Disk’s checks: nothing running in it, \
                 no repository, not State or source, a reading under 10 minutes old. The person is \
                 asked every time unless they allowed it; the answer says what moved and what was \
                 refused, and why."
            ),
            json!({
                "paths": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description":
                        "Folders relative to your checkout, as disk_checkout names them \
                         (\"target\", \"web/.next\"); at most 10.",
                },
            }),
            &["paths"],
        ));
    }
    tools
}

/// What the server tells every agent of them.
pub fn instructions(may_move: bool) -> String {
    let asked = if may_move {
        format!(
            "disk_trash asks the person to move your checkout’s build output to the {}, through \
             Disk’s checks; or ",
            Os::HERE.trash()
        )
    } else {
        String::new()
    };
    format!(
        "Disk use (Overterm’s Disk): when a build, an install or a write fails with \"No space \
         left on device\" (ENOSPC, errno 28), ask disk_free for the room left on your checkout’s \
         volume, then disk_checkout for what in your own checkout takes it — by class, each folder \
         with what brings it back (a build, an install) — and disk_worktrees for your repository’s \
         worktrees by size. Never delete to make room on your own: {asked}tell the person what is \
         big and how it comes back, and they free it on the Disk page. Don’t retry a failing build \
         in a loop while the disk is full."
    )
}

#[cfg(test)]
mod tests;
