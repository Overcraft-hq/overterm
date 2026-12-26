//! What a real shell told the pane, waited for.

use super::*;
use ghostty_vt::CommandStep;

pub fn prompts(pane: &TerminalPane, count: usize) -> bool {
    pane.text().lines().filter(|line| line.starts_with('$')).count() >= count
}

/// Runs a line and gives what the app was told of it, up to the next prompt.
/// The shell is to be at one: what it said of that is not of this line.
pub fn told(
    pane: &Pane,
    line: &str,
    all: &Arc<Mutex<Vec<CommandStep>>>,
    cx: &mut VisualTestContext,
) -> Vec<CommandStep> {
    let waits = |all: &[CommandStep]| all.last() == Some(&CommandStep::Input);
    until(pane, cx, |_| waits(&all.lock().unwrap()));
    all.lock().unwrap().clear();
    run(pane, line, cx);
    until(pane, cx, |_| {
        let all = all.lock().unwrap();
        waits(&all) && all.iter().any(|step| matches!(step, CommandStep::End { .. }))
    });
    all.lock().unwrap().clone()
}

pub fn ended(steps: &[CommandStep]) -> Option<(i32, Duration)> {
    steps.iter().find_map(|step| match step {
        CommandStep::End { exit_code, ran } => Some(((*exit_code)?, (*ran)?)),
        _ => None,
    })
}

pub fn home(pane: &Pane, cx: &mut VisualTestContext) -> PathBuf {
    pane.update(cx, |pane, _| {
        let platform = pane._platform.as_ref().expect("a platform");
        platform.folders().path(overterm_platform::Folder::Home).to_owned()
    })
}

/// The cell a text on the screen begins at, the last of them.
pub fn find(pane: &TerminalPane, text: &str) -> Option<(u16, u16)> {
    let screen = pane.terminal.frame().text();
    let rows: Vec<&str> = screen.lines().collect();
    let row = rows.iter().rposition(|line| line.contains(text))?;
    let before = &rows[row][..rows[row].rfind(text)?];
    let wide = |char: char| if ('\u{1100}'..'\u{ffff}').contains(&char) { 2 } else { 1 };
    Some((before.chars().map(wide).sum(), row as u16))
}

/// Clicks some cells after a text's beginning, then types there: where the
/// shell has its cursor is seen from that.
pub fn click_and_type(pane: &Pane, on: &str, after: u16, typed: &str, cx: &mut VisualTestContext) {
    until(pane, cx, |pane| find(pane, on).is_some());
    let (col, row) = pane.update(cx, |pane, _| find(pane, on)).unwrap();
    let at = cell(pane, col + after, row, cx);
    cx.simulate_click(at, gpui::Modifiers::none());
    pane.update(cx, |pane, cx| pane.type_text(typed, cx));
}
