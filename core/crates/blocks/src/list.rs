//! What a pane has run, as a list to pick from (Swift's `PaneCommandList`):
//! newest first, failures only if asked, filtered by text; each command's own
//! output out of the scrollback's text; and what is said of one.

use std::collections::BTreeMap;

use crate::CommandBlock;
use crate::text;

/// The most rows a command's line may wrap onto and still be found.
pub const WRAP_ROWS: usize = 4;

/// The blocks as the list shows them: newest first, the running one too;
/// `failures_only` keeps those that exited non-zero; `filter` matches the
/// command, case aside.
pub fn rows(blocks: &[CommandBlock], failures_only: bool, filter: &str) -> Vec<CommandBlock> {
    let needle = text::trim_spaces(filter).to_lowercase();
    distinct(blocks)
        .into_iter()
        .rev()
        .filter(|block| {
            (!failures_only || block.failed())
                && (needle.is_empty() || block.command.to_lowercase().contains(&needle))
        })
        .collect()
}

/// A command as compared: `;` out, runs of white space one space. zsh titles
/// a loop twice — as typed and as it expanded it — and both are one command.
pub fn normalized(command: &str) -> String {
    command.replace(';', " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The blocks with each run of the same command (normalized, side by side)
/// folded into its newest, which takes the older's rows in.
pub fn distinct(blocks: &[CommandBlock]) -> Vec<CommandBlock> {
    let mut kept: Vec<CommandBlock> = Vec::new();
    for block in blocks {
        match kept.last_mut() {
            Some(last) if normalized(&last.command) == normalized(&block.command) => {
                let mut merged = block.clone();
                merged.start_row = last.start_row.min(block.start_row);
                if merged.exit.is_none() && merged.seconds.is_none() {
                    merged.exit = last.exit;
                    merged.seconds = last.seconds;
                }
                *last = merged;
            }
            _ => kept.push(block.clone()),
        }
    }
    kept
}

/// A row as compared: no spaces, no `;` — a soft wrap at a space leaves none
/// to trim back, and zsh's titles differ in `;`.
fn squeeze(text: &str) -> String {
    text.chars().filter(|c| !text::is_space(*c) && *c != ';').collect()
}

/// Each block's output, by its id, from `whole` — the scrollback's text, a row
/// a line. Walked from the newest: a block's line is the last one before the
/// next block's that ends with its command (joined with up to [`WRAP_ROWS`]
/// rows above it), and its output everything between that line and the next
/// block's. A block whose line scrolled out of what is kept has none; blocks
/// folded by [`distinct`] share theirs.
pub fn outputs(whole: &str, blocks: &[CommandBlock]) -> BTreeMap<i64, String> {
    let lines: Vec<&str> = whole.split('\n').collect();
    let squeezed: Vec<String> = lines.iter().map(|line| squeeze(line)).collect();
    let mut found = BTreeMap::new();
    let mut end = lines.len();
    for block in distinct(blocks).iter().rev() {
        let command = squeeze(&block.command);
        if command.is_empty() || end == 0 {
            continue;
        }
        // A finished command's line has something after it, the next prompt
        // at least: a last line with nothing after is the command typed again.
        let newest = end == lines.len() && !block.is_running();
        let find = |limit: usize| -> Option<(usize, usize)> {
            for index in (0..limit).rev() {
                if squeezed[index].is_empty() {
                    continue;
                }
                if newest && !squeezed[index + 1..end].iter().any(|row| !row.is_empty()) {
                    continue;
                }
                let mut joined = String::new();
                let lowest = (index + 1).saturating_sub(WRAP_ROWS);
                for row in (lowest..=index).rev() {
                    joined = format!("{}{joined}", squeezed[row]);
                    if text::has_suffix(&joined, &command) {
                        return Some((index, row));
                    }
                    // Only the command's own tail so far: a row wrapped above it.
                    if !text::has_suffix(&command, &joined) {
                        break;
                    }
                }
            }
            None
        };
        // A located command's line is where the ledger says it began, give or
        // take a wrap: looked for there first.
        let near = if block.is_located() {
            end.min(
                usize::try_from(block.start_row)
                    .unwrap_or(usize::MAX)
                    .saturating_add(WRAP_ROWS + 2),
            )
        } else {
            end
        };
        let hit = if near < end { find(near) } else { None }.or_else(|| find(end));
        let Some((start, top)) = hit else { continue };
        // The newest finished command's output ends before the prompt after it.
        let mut stop = end;
        if newest
            && let Some(prompt) = (start + 1..end).rev().find(|row| !squeezed[*row].is_empty())
        {
            stop = prompt;
        }
        let output = text::trim(&lines[start + 1..stop].join("\n")).to_string();
        for other in blocks {
            if squeeze(&other.command) == command
                && other.start_row >= block.start_row
                && other.end_row <= block.end_row
            {
                found.insert(other.id, output.clone());
            }
        }
        found.insert(block.id, output);
        end = top;
    }
    found
}

/// What the header says once a command's output is copied.
pub fn copied(text: &str, block: &CommandBlock) -> String {
    let lines = if text.is_empty() { 0 } else { text.split('\n').count() };
    format!("Copied {lines} line{} of {}", if lines == 1 { "" } else { "s" }, short(&block.command))
}

/// A command as the header names it: its first line's first 40 characters.
pub fn short(command: &str) -> String {
    let line = text::lines(command).into_iter().find(|line| !line.is_empty()).unwrap_or(command);
    if text::count(line) > 40 { format!("{}…", text::prefix(line, 39)) } else { line.to_string() }
}

/// What an agent is handed of one command's output: its last `lines` lines,
/// at most `characters` long, and how much was left out said above it.
pub fn bounded(output: &str, lines: i64, characters: usize) -> String {
    let all = text::lines(output);
    let keep = usize::try_from(lines.max(1)).unwrap_or(usize::MAX).min(all.len());
    let mut kept: Vec<&str> = all[all.len() - keep..].to_vec();
    let mut length = kept.len() - 1 + kept.iter().map(|line| text::count(line)).sum::<usize>();
    while length > characters && kept.len() > 1 {
        length -= text::count(kept.remove(0)) + 1;
    }
    let mut out = kept.join("\n");
    let cut = text::count(&out) > characters;
    if cut {
        out = text::suffix(&out, characters).to_string();
    }
    let dropped = all.len() - kept.len();
    if dropped > 0 {
        return format!(
            "({dropped} earlier line{} left out)\n{out}",
            if dropped == 1 { "" } else { "s" }
        );
    }
    if cut { format!("(its start left out)\n{out}") } else { out }
}

/// What an agent is handed in place of the output of a pane that printed
/// Terraform's sensitive values: the exit code only.
pub fn withheld(block: &CommandBlock) -> String {
    let exit = match block.exit {
        Some(exit) => format!("It exited {exit}."),
        None => "Its exit code wasn't reported.".into(),
    };
    format!("{exit} Its output isn't sent: this pane showed Terraform's sensitive values.")
}

/// The question an agent is started with about `block`.
pub fn question(block: &CommandBlock) -> String {
    match block.exit {
        Some(exit) if exit != 0 => format!("Why did `{}` fail (exit {exit})?", block.command),
        _ => format!("About `{}` and its output:", block.command),
    }
}
