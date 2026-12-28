//! The tasks and the checkouts for a list of everything: read once, when somebody asks,
//! whether the board is on screen or not.

use std::path::PathBuf;

use gpui::{App, Entity, Task, Window};
use overterm_layout::TabId;
use overterm_tasks::board::{self, Column, Worktree};
use overterm_window::{Row, RowKind, go_to_tab};

use crate::known::{Does, Known, Read, folders, tabs};

/// Without those put away, which only the board brings back.
pub(crate) fn rows(known: &Entity<Known>, front: Option<PathBuf>, cx: &mut App) -> Task<Vec<Row>> {
    let known = known.downgrade();
    // A window can't be read before it is done with what it does.
    cx.spawn(async move |cx| {
        let read = known.update(cx, |it, cx| {
            let folders = folders(cx).into_iter().map(|it| it.1).collect();
            it.source.clone().read(front, folders, cx)
        });
        let Ok(read) = read else { return Vec::new() };
        let read = read.await;
        let made = known.update(cx, |_, cx| {
            let own = cx.weak_entity();
            let main = read.main.as_ref().map(|it| it.path.clone());
            all(&read, &tabs(Some(&read.real), cx), move |what, window, cx| {
                let _ = own.update(cx, |it, cx| match what {
                    Does::Open(folder) if Some(&folder) == main.as_ref() => {
                        it.asks(Does::OpenNew(folder), window, cx);
                    }
                    what => it.asks(what, window, cx),
                });
            })
        });
        made.unwrap_or_default()
    })
}

fn all(
    read: &Read,
    tabs: &[board::Tab<TabId>],
    asks: impl Fn(Does, &mut Window, &mut App) + Clone + 'static,
) -> Vec<Row> {
    let checkouts: Vec<Worktree> = read.main.iter().chain(&read.worktrees).cloned().collect();
    let rows = board::rows(&read.tasks, &checkouts, tabs);
    let rows = rows.into_iter().filter(|it| it.column != Column::Archived).map(|row| {
        let (tab, folder, asks) = (row.tab.copied(), row.worktree.to_owned(), asks.clone());
        let opens = move |window: &mut Window, cx: &mut App| match tab {
            Some(tab) => cx.defer(move |cx| go_to_tab(tab, cx)),
            None => asks(Does::Open(folder.clone()), window, cx),
        };
        let (kind, id) = match row.task {
            Some(_) => (RowKind::Task, "task"),
            None => (RowKind::Checkout, "checkout"),
        };
        let name = row.worktree.file_name().unwrap_or_default().to_string_lossy();
        let mut said = Vec::new();
        if row.task.is_some() {
            said.push(row.column.title().to_owned());
        }
        if row.branch != row.title {
            said.push(row.branch.to_owned());
        }
        said.push(name.into_owned());
        if tab.is_none() {
            said.push("no tab open".to_owned());
        }
        let id = format!("{id}:{}", row.worktree.display());
        Row::new(kind, id, row.title.to_owned(), opens).detail(said.join(" · "))
    });
    rows.collect()
}
