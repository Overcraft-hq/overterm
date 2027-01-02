//! What a pane has run (issue-tracker#189; Swift's `PaneBlocks`, `PaneCommandList` and
//! `TerminalWindowController+PaneCommands`): each pane's commands as its shell said them,
//! and what is done with them from the window — Copy the Last Command's Output (⇧⌘C), Run
//! the Last Command Again (⌘R, typed: Return is the person's), and Commands Run in This
//! Pane… (⇧⌘H), the list laid over the window to type one again, copy its output or hand it
//! to an agent. Which rows the list shows, each command's output out of the pane's text and
//! what is said of one are `overterm-blocks`', which the Swift app's answers hold to.
//!
//! - **Followed from the pane's birth** ([`follow`]): what a shell says of its commands is
//!   kept, a pane at a time, for as long as the pane lives.
//! - **Nothing is read until it is asked for**: a command's output is found in what the pane
//!   printed when it is copied or sent, beside the interface.
//! - Jumping to a command in the scrollback isn't here yet: the pane says where each of its
//!   commands is (`TerminalPane::placed_commands`) and scrolls there (`show_row`).

mod record;
mod view;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::SystemTime;

use ghostty_vt::Event;
use gpui::{App, AppContext as _, Context, Entity, EntityId, Global, Subscription, Window};
use overterm_agents::brief::{Brief, Came};
use overterm_blocks::CommandBlock;
use overterm_blocks::list::{self, bounded, copied, short};
use overterm_terminal::{PaneEvent, TerminalPane};
use overterm_window::commands::Blocks;
use overterm_window::{Corner, Workspace};

pub use record::Record;
pub use view::CommandList;

/// The most lines of a pane read for a command's output: its newest.
const LINES: usize = 10_000;
/// What an agent is handed of one output: Swift's `PaneCommandList.bounded`'s.
const AGENT_LINES: i64 = 200;
const AGENT_CHARACTERS: usize = 16_000;

/// Every pane's record, by its terminal, and the folder its shell said last.
#[derive(Default)]
struct Ledgers {
    panes: HashMap<EntityId, (Record, Subscription, Subscription)>,
    folders: HashMap<EntityId, PathBuf>,
    finished: Vec<Heard>,
}

impl Global for Ledgers {}

/// Who is told of a command that ended.
type Heard = Rc<dyn Fn(&Finished, &mut App)>;

/// A command that ended in a pane, as its shell said it: what the history keeps.
#[derive(Clone, Debug, PartialEq)]
pub struct Finished {
    pub command: String,
    /// Where it ran, as the shell said last: this machine's, never one over ssh.
    pub folder: Option<PathBuf>,
    pub exit: Option<i64>,
    pub seconds: Option<f64>,
}

/// `heard` is told of every command that ends in a followed pane, but one typed
/// with a space first.
pub fn on_finished(heard: impl Fn(&Finished, &mut App) + 'static, cx: &mut App) {
    cx.default_global::<Ledgers>().finished.push(Rc::new(heard));
}

/// Keeps what `pane`'s shell says of its commands, for as long as it lives.
pub fn follow(pane: &Entity<TerminalPane>, cx: &mut App) {
    let id = pane.entity_id();
    let hearing = cx.subscribe(pane, move |_, event: &PaneEvent, cx| {
        let ledgers = cx.default_global::<Ledgers>();
        let mark = match event {
            PaneEvent::Said(Event::Command(mark)) => mark,
            PaneEvent::Said(Event::Directory(directory)) => {
                let is_ours = directory.path.is_absolute()
                    && directory
                        .host
                        .as_deref()
                        .is_none_or(|it| it.is_empty() || it == "localhost");
                if is_ours {
                    ledgers.folders.insert(id, directory.path.clone());
                } else {
                    ledgers.folders.remove(&id);
                }
                return;
            }
            _ => return,
        };
        let now = SystemTime::now();
        let Some((record, ..)) = ledgers.panes.get_mut(&id) else { return };
        let Some(block) = record.step(&mark.step, now) else { return };
        let finished = Finished {
            command: block.command,
            folder: ledgers.folders.get(&id).cloned(),
            exit: block.exit,
            seconds: block.seconds,
        };
        for heard in ledgers.finished.clone() {
            heard(&finished, cx);
        }
    });
    let going = cx.observe_release(pane, move |_, cx| {
        let ledgers = cx.default_global::<Ledgers>();
        ledgers.panes.remove(&id);
        ledgers.folders.remove(&id);
    });
    cx.default_global::<Ledgers>().panes.insert(id, (Record::default(), hearing, going));
}

/// What `pane` has run, as far as it is followed.
pub fn record_of(pane: &Entity<TerminalPane>, cx: &App) -> Record {
    let ledgers = cx.try_global::<Ledgers>();
    let record = ledgers.and_then(|it| it.panes.get(&pane.entity_id()));
    record.map(|it| it.0.clone()).unwrap_or_default()
}

/// Does what the window was asked of the pane in front.
pub fn act(
    asked: Blocks,
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let Some(terminal) = workspace.front_terminal().cloned() else { return };
    let record = record_of(&terminal, cx);
    match asked {
        Blocks::List if record.blocks().is_empty() => {
            say(workspace, &terminal, record.nothing(), window, cx);
        }
        Blocks::List => view::toggle(workspace, terminal, record, window, cx),
        Blocks::CopyOutput | Blocks::Rerun => {
            let Some(block) = record.last_finished().cloned() else {
                return say(workspace, &terminal, record.nothing(), window, cx);
            };
            if asked == Blocks::Rerun {
                rerun(workspace, &terminal, &block, window, cx);
            } else {
                copy_output(&terminal, &record, block, window, cx);
            }
        }
    }
}

/// Said in the window's corner, about a pane.
fn say(
    workspace: &mut Workspace,
    terminal: &Entity<TerminalPane>,
    words: String,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let title = terminal.read(cx).title().to_owned();
    let title = if title.is_empty() { "Terminal".to_owned() } else { title };
    let corner = Corner { title: title.into(), words: words.into(), open: None };
    let _ = workspace.show_corner(corner, |_, _, _| {}, window, cx);
}

/// Typed at the prompt, never run: the Return is the person's.
fn rerun(
    workspace: &mut Workspace,
    terminal: &Entity<TerminalPane>,
    block: &CommandBlock,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    terminal.update(cx, |it, cx| it.paste_text(&block.command, cx));
    workspace.focus_front(window, cx);
}

/// One command's output, out of what the pane printed: read beside the interface.
fn output_of(
    terminal: &Entity<TerminalPane>,
    record: &Record,
    block: &CommandBlock,
    cx: &mut App,
) -> gpui::Task<String> {
    let printed = terminal.read(cx).printed(LINES);
    let (blocks, id) = (record.blocks().to_vec(), block.id);
    cx.background_spawn(async move {
        let whole = printed().map(|it| overterm_blocks::export::plain(&it)).unwrap_or_default();
        list::outputs(&whole, &blocks).remove(&id).unwrap_or_default()
    })
}

fn copy_output(
    terminal: &Entity<TerminalPane>,
    record: &Record,
    block: CommandBlock,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let reading = output_of(terminal, record, &block, cx);
    let terminal = terminal.clone();
    cx.spawn_in(window, async move |workspace, cx| {
        let text = reading.await;
        let _ = workspace.update_in(cx, |it, window, cx| {
            let words = if text.is_empty() {
                format!("{} printed nothing to copy", short(&block.command))
            } else {
                let words = copied(&text, &block);
                it.copy(text, cx);
                words
            };
            say(it, &terminal, words, window, cx);
        });
    })
    .detach();
}

/// Its output to an agent, with the command it came from and the question: shown before it
/// is sent.
fn ask_agent(
    workspace: &mut Workspace,
    terminal: &Entity<TerminalPane>,
    record: &Record,
    block: CommandBlock,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let reading = output_of(terminal, record, &block, cx);
    let folder = workspace.folder_of(terminal).map(ToOwned::to_owned);
    cx.spawn_in(window, async move |workspace, cx| {
        let text = reading.await;
        let text = if text.is_empty() {
            "(its output is no longer in the scrollback)".to_owned()
        } else {
            bounded(&text, AGENT_LINES, AGENT_CHARACTERS)
        };
        let subject = if block.failed() {
            format!("{}, which failed", short(&block.command))
        } else {
            format!("what {} printed", short(&block.command))
        };
        let exit = block.exit.and_then(|it| i32::try_from(it).ok());
        let brief = Brief {
            subject,
            text,
            came: Some(Came { line: block.command.clone(), exit }),
            question: list::question(&block),
            folder,
            ..Brief::default()
        };
        let _ = workspace.update_in(cx, |it, window, cx| it.ask_agent(brief, window, cx));
    })
    .detach();
}
