//! Who asks, in the words of every question.

use overterm_settings::visible;

/// Who works in a pane, as the window knows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Who {
    /// The tab's title.
    pub tab: String,
    /// The folder of the checkout it works in now.
    pub checkout: Option<String>,
    /// The agent's name: `Claude`, `Codex`.
    pub agent: Option<String>,
}

/// The line under a question's title. A shell gives its tab a title itself, so
/// it is one line with every character in sight: a title can't draw a second
/// asker under the first. `None`: the pane has closed.
pub(crate) fn line(who: Option<&Who>, by_command: bool) -> String {
    let through = if by_command { "the overterm command" } else { "MCP" };
    let Some(who) = who else {
        return format!("Asked through {through} by a pane that is no longer open");
    };
    let folder = match &who.checkout {
        Some(checkout) if *checkout != who.tab => format!(" ({})", shown(checkout)),
        _ => String::new(),
    };
    let agent = who.agent.as_deref().unwrap_or("an agent");
    format!("Asked through {through} by {agent} in the tab “{}”{folder}", shown(&who.tab))
}

fn shown(text: &str) -> String {
    // What ends a line, for one who reads it: `\r\n` is one end.
    let ends = |c| {
        matches!(c, '\n' | '\r' | '\u{B}' | '\u{C}' | '\u{85}' | '\u{2028}' | '\u{2029}' | '\t')
    };
    visible::displayed(&text.replace("\r\n", " ").replace(ends, " "))
}
