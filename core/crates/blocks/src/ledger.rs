//! What a pane has run, and where it is in the scrollback (Swift's
//! `CommandLedger` and `CommandBlock`).
//!
//! Ghostty's C API gives no prompt marks or command boundaries, so the
//! ledger is assembled from the three things it does push: the title the
//! shell integration sets to the running command, `COMMAND_FINISHED` with the
//! exit code and duration, and the scrollbar. The scrollbar's `total` is the
//! clock: a command starts at the row that doesn't exist yet and ends at the
//! last one that does. Without shell integration it stays empty — nothing is
//! drawn rather than drawn wrong.

use std::time::SystemTime;

use crate::text;

/// One command a pane ran: what it was, which rows of the scrollback it
/// occupies, and how it went.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandBlock {
    pub id: i64,
    pub command: String,
    /// The first row of its output, counted from the oldest row the terminal
    /// still holds; shifted with the scrollback when it is trimmed.
    pub start_row: u64,
    /// Its last row; while it runs, the newest row there is.
    pub end_row: u64,
    /// None while it runs.
    pub exit: Option<i64>,
    pub seconds: Option<f64>,
    /// When `COMMAND_FINISHED` came: with `seconds`, when it ran.
    pub finished_at: Option<SystemTime>,
    /// Its rows were cleared from the scrollback (`clear`, `\e[3J`, an agent
    /// redrawing its transcript): listed still, but at no row.
    pub lost: bool,
}

impl CommandBlock {
    pub fn new(id: i64, command: impl Into<String>, start_row: u64, end_row: u64) -> Self {
        CommandBlock {
            id,
            command: command.into(),
            start_row,
            end_row,
            exit: None,
            seconds: None,
            finished_at: None,
            lost: false,
        }
    }

    /// The same block, finished with `exit` after `seconds`.
    pub fn ended(mut self, exit: Option<i64>, seconds: Option<f64>) -> Self {
        self.exit = exit;
        self.seconds = seconds;
        self
    }

    pub fn is_running(&self) -> bool {
        self.exit.is_none() && self.seconds.is_none()
    }

    pub fn failed(&self) -> bool {
        self.exit.unwrap_or(0) != 0
    }

    pub fn rows(&self) -> u64 {
        if self.end_row > self.start_row { self.end_row - self.start_row + 1 } else { 0 }
    }

    /// Whether its rows are real — whether anything it printed scrolled. The
    /// scrollbar doesn't move until output falls off the top, so a command
    /// whose output fits on screen has no row anyone can name; nothing that
    /// draws at a row draws for it. A lost block is at no row either.
    pub fn is_located(&self) -> bool {
        !self.lost && self.end_row > self.start_row
    }

    /// "exit 2 · 8.1 s", "4.2 s", "running": what its row says after the
    /// command itself.
    pub fn detail(&self) -> String {
        let Some(seconds) = self.seconds else { return "running".into() };
        let time = if seconds < 10.0 {
            format!("{seconds:.1} s")
        } else {
            format!("{} s", seconds.round() as i64)
        };
        match self.exit {
            Some(exit) if exit != 0 => format!("exit {exit} · {time}"),
            _ => time,
        }
    }

    /// What a mark on the scroll map says under the pointer: "make test —
    /// exit 2 · 8.1 s", a long command cut at 120 characters.
    pub fn map_label(&self) -> String {
        let command = if text::count(&self.command) > 120 {
            format!("{}…", text::prefix(&self.command, 119))
        } else {
            self.command.clone()
        };
        format!("{command} — {}", self.detail())
    }
}

/// What a pane has run, and where it is in the scrollback. Pure: every case
/// that goes wrong here is row arithmetic, and none needs a terminal.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommandLedger {
    blocks: Vec<CommandBlock>,
    total: u64,
    offset: u64,
    rows: u64,
    next_id: i64,
    /// Closed because the prompt came back before its exit arrived; the exit
    /// still belongs to it.
    closed_by_prompt: Option<i64>,
}

impl CommandLedger {
    /// Beyond this the oldest blocks go.
    pub const LIMIT: usize = 200;

    pub fn new() -> Self {
        CommandLedger::default()
    }

    pub fn blocks(&self) -> &[CommandBlock] {
        &self.blocks
    }

    /// Rows the terminal holds.
    pub fn total(&self) -> u64 {
        self.total
    }

    /// The viewport's top row.
    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// The viewport's height.
    pub fn rows(&self) -> u64 {
        self.rows
    }

    pub fn running(&self) -> Option<&CommandBlock> {
        self.blocks.last().filter(|block| block.is_running())
    }

    /// The newest finished block — what "copy the last output" means.
    pub fn last_finished(&self) -> Option<&CommandBlock> {
        self.blocks.iter().rev().find(|block| !block.is_running())
    }

    pub fn failures(&self) -> Vec<&CommandBlock> {
        self.blocks.iter().filter(|block| block.failed()).collect()
    }

    /// The failures anything row-based can point at.
    pub fn located_failures(&self) -> Vec<&CommandBlock> {
        self.blocks.iter().filter(|block| block.failed() && block.is_located()).collect()
    }

    /// The failures framed on screen and walked by ⌥⌘↓: none while a command
    /// runs, as a program running owns the screen and old rows no longer say
    /// what is drawn.
    pub fn framed_failures(&self) -> Vec<&CommandBlock> {
        if self.running().is_none() { self.located_failures() } else { Vec::new() }
    }

    /// Where the viewport is; also how the ledger learns rows were dropped.
    /// A trim takes a page off the top of a full scrollback; a shrink to the
    /// screen alone, or by more than half, is the scrollback cleared.
    pub fn scrolled(&mut self, total: u64, offset: u64, rows: u64) {
        if total < self.total {
            let dropped = self.total - total;
            if total <= rows || dropped > total {
                self.cleared();
            } else {
                self.shift(dropped);
            }
        }
        self.total = total;
        self.offset = offset;
        self.rows = rows;
        // The newest block owns every row down to the end, running or not:
        // the scroll its last lines caused can arrive after its exit. The next
        // command starting freezes it.
        if let Some(last) = self.blocks.last_mut()
            && total > 0
            && !last.lost
        {
            last.end_row = (total - 1).max(last.end_row);
        }
    }

    /// Whether a title is the shell saying where it is rather than what it
    /// runs: the folder (whole, from `home` as `~`, its last name, or
    /// Ghostty's zsh `…/` and the last three), a bare path, `user@host:path`.
    /// `cd` survives: the shell announces it as `cd …` first.
    pub fn is_prompt(title: &str, cwd: Option<&str>, home: &str) -> bool {
        let title = text::trim(title);
        if title.is_empty() {
            return true;
        }
        if let Some(cwd) = cwd {
            let short = if text::has_prefix(cwd, home) {
                format!("~{}", &cwd[home.len()..])
            } else {
                cwd.to_string()
            };
            if title == cwd || title == short || title == last_path_component(cwd) {
                return true;
            }
            if let Some(rest) = title.strip_prefix('…')
                && rest.starts_with('/')
                && (text::has_suffix(&short, rest) || text::has_suffix(cwd, rest))
            {
                return true;
            }
        }
        let bare = !title.contains(' ');
        if bare && (title.starts_with('~') || title.starts_with('/') || title.starts_with("…/")) {
            return true;
        }
        is_user_at_host(title)
    }

    /// The prompt is back: whatever was running has ended, and this isn't a
    /// new command. Its exit may still come after (`finished`).
    pub fn prompted(&mut self) {
        let Some(last) = self.blocks.last_mut() else { return };
        if !last.is_running() {
            return;
        }
        last.seconds = Some(0.0);
        self.closed_by_prompt = Some(last.id);
    }

    /// The shell set its title: with shell integration, the command it is
    /// about to run. Only when nothing runs — a title that comes while one
    /// does is the program's own — unless it is the running command said in
    /// full (a zsh that titles a shorter line first).
    pub fn began(&mut self, command: &str) {
        let trimmed = text::trim(command);
        if trimmed.is_empty() {
            return;
        }
        if let Some(last) = self.blocks.last_mut()
            && last.is_running()
        {
            if Self::completes(&last.command, trimmed) {
                last.command = trimmed.to_string();
            }
            return;
        }
        self.closed_by_prompt = None;
        self.blocks.push(CommandBlock::new(self.next_id, trimmed, self.total, self.total));
        self.next_id += 1;
        if self.blocks.len() > Self::LIMIT {
            let extra = self.blocks.len() - Self::LIMIT;
            self.blocks.drain(..extra);
        }
    }

    /// Whether `title` is `running` said in full: `running` a shorter start
    /// of it, less a trailing ellipsis.
    pub fn completes(running: &str, title: &str) -> bool {
        let mut start = running;
        for mark in ["...", "…"] {
            if text::has_suffix(start, mark) {
                start = &start[..start.len() - mark.len()];
            }
        }
        let start = text::trim_spaces(start);
        !start.is_empty()
            && text::count(title) > text::count(running)
            && text::has_prefix(title, start)
    }

    /// `COMMAND_FINISHED`. Without a title first there is no block to close,
    /// and none is invented.
    pub fn finished(&mut self, exit_code: Option<i64>, seconds: f64, now: SystemTime) {
        let closed = self.closed_by_prompt;
        let total = self.total;
        let Some(last) = self.blocks.last_mut() else { return };
        if !(last.is_running() || Some(last.id) == closed) {
            return;
        }
        self.closed_by_prompt = None;
        last.exit = Some(exit_code.unwrap_or(0));
        last.seconds = Some(seconds);
        last.finished_at = Some(now);
        last.end_row = if total > 0 { (total - 1).max(last.end_row) } else { last.start_row };
    }

    /// The scrollback was trimmed by `dropped` rows: everything moves down,
    /// and whatever fell off the top goes.
    fn shift(&mut self, dropped: u64) {
        self.blocks.retain_mut(|block| {
            if block.lost {
                return true;
            }
            if block.end_row < dropped {
                return false;
            }
            block.start_row = block.start_row.saturating_sub(dropped);
            block.end_row -= dropped;
            true
        });
    }

    /// The scrollback was cleared: finished blocks stay listed at no row; what
    /// runs owns whatever is there now.
    fn cleared(&mut self) {
        for block in &mut self.blocks {
            if block.is_running() {
                block.start_row = 0;
                block.end_row = 0;
            } else {
                block.lost = true;
            }
        }
    }

    /// The next framed failure after the viewport, wrapping — ⌥⌘↓.
    pub fn next_failure(&self, after: u64) -> Option<&CommandBlock> {
        let framed = self.framed_failures();
        framed.iter().find(|block| block.start_row > after).or(framed.first()).copied()
    }

    /// How far to scroll to put `row` at the top of the viewport; positive is
    /// down.
    pub fn lines_to_reach(&self, row: u64) -> i64 {
        (row as i64).wrapping_sub(self.offset as i64)
    }

    /// Where a block sits in the scroll map, as fractions of the scrollback.
    pub fn position(&self, block: &CommandBlock) -> Option<(f64, f64)> {
        if self.total == 0 || !block.is_located() {
            return None;
        }
        let start = block.start_row as f64 / self.total as f64;
        let end = (block.end_row.saturating_add(1)).min(self.total) as f64 / self.total as f64;
        Some((start, start.max(end)))
    }

    /// The viewport's own place in it, for the map's thumb.
    pub fn viewport(&self) -> Option<(f64, f64)> {
        if self.total == 0 || self.rows == 0 {
            return None;
        }
        let start = self.offset as f64 / self.total as f64;
        let end =
            (self.offset.saturating_add(self.rows)).min(self.total) as f64 / self.total as f64;
        Some((start, start.max(end)))
    }

    /// The row a point on the scroll map stands for, `fraction` of the way
    /// down it.
    pub fn row_at_fraction(&self, fraction: f64) -> u64 {
        if self.total == 0 {
            return 0;
        }
        let clamped = fraction.clamp(0.0, 1.0);
        ((clamped * self.total as f64).floor() as u64).min(self.total - 1)
    }

    /// The deepest the viewport's top row can be.
    pub fn last_offset(&self) -> u64 {
        self.total.saturating_sub(self.rows)
    }

    /// The top row that puts `row` at the top, as far as the scrollback lets
    /// it — a click on the map.
    pub fn offset_top(&self, row: u64) -> u64 {
        row.min(self.last_offset())
    }

    /// The top row that puts `row` in the middle — a drag.
    pub fn offset_centred_on(&self, row: u64) -> u64 {
        let half = self.rows / 2;
        row.saturating_sub(half).min(self.last_offset())
    }

    /// The command whose mark is nearest `fraction` of the way down the map,
    /// within `tolerance` — what the pointer is on.
    pub fn block_near_fraction(&self, fraction: f64, tolerance: f64) -> Option<&CommandBlock> {
        let mut best: Option<(&CommandBlock, f64)> = None;
        for block in &self.blocks {
            let Some((start, _)) = self.position(block) else { continue };
            let distance = (start - fraction).abs();
            if distance <= tolerance && distance < best.map_or(f64::INFINITY, |(_, it)| it) {
                best = Some((block, distance));
            }
        }
        best.map(|(block, _)| block)
    }

    /// What the scroll map says to a screen reader: the map as words.
    pub fn accessibility_summary(&self) -> String {
        if self.blocks.is_empty() {
            return "No commands yet".into();
        }
        let mut parts = vec![if self.blocks.len() == 1 {
            "1 command".to_string()
        } else {
            format!("{} commands", self.blocks.len())
        }];
        let failed = self.failures().len();
        parts.push(if failed == 0 { "none failed".into() } else { format!("{failed} failed") });
        if self.running().is_some() {
            parts.push("1 running".into());
        }
        parts.join(", ")
    }
}

/// `NSString.lastPathComponent`: the last name, trailing slashes aside; `/`
/// itself is `/`.
fn last_path_component(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return if path.is_empty() { "" } else { "/" };
    }
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

/// `user@host:path`, nothing else: no spaces, a user, a host, a path from `~`
/// or `/`.
fn is_user_at_host(title: &str) -> bool {
    if title.contains(' ') {
        return false;
    }
    let Some(at) = title.find('@') else { return false };
    if at == 0 {
        return false;
    }
    let Some(colon) = title[at..].find(':').map(|it| it + at) else { return false };
    let host = &title[at + 1..colon];
    let path = &title[colon + 1..];
    !host.is_empty() && (path.starts_with('~') || path.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pane that has printed `total` lines, scrolled to the bottom.
    fn at(ledger: &mut CommandLedger, total: u64) {
        ledger.scrolled(total, total.saturating_sub(40), total.min(40));
    }

    #[test]
    fn a_command_spans_the_rows_it_printed() {
        let mut ledger = CommandLedger::new();
        at(&mut ledger, 100);
        ledger.began("pnpm build");
        at(&mut ledger, 142);
        ledger.finished(Some(0), 8.1, SystemTime::UNIX_EPOCH);
        let block = &ledger.blocks()[0];
        assert_eq!((block.start_row, block.end_row, block.rows()), (100, 141, 42));
        assert_eq!(block.detail(), "8.1 s");
    }

    #[test]
    fn a_folder_under_home_is_the_prompt() {
        let home = "/home/made-up";
        let cwd = "/home/made-up/src/app";
        assert!(CommandLedger::is_prompt("~/src/app", Some(cwd), home));
        assert!(CommandLedger::is_prompt(
            "…/src/app/My Folder",
            Some("/home/made-up/work/src/app/My Folder"),
            home
        ));
        assert!(!CommandLedger::is_prompt("~/src/app x", Some(cwd), home));
    }
}
