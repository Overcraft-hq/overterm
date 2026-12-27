//! A pane's whole output, read in the editor or saved to a file (Swift's
//! `PaneOutputExport`): what goes out, scrubbed where the caller says, and
//! refused where the pane printed Terraform's secrets.

/// Whether a pane's output goes out, and as what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Text(String),
    Refused(String),
}

/// `text` as the pane holds it; `scrub` what is done to a selection the
/// pane's kind asks to be scrubbed (a pod's output through the masking rules).
pub fn decide(
    text: Option<&str>,
    terraform_sensitive: bool,
    scrub: impl FnOnce(&str) -> String,
) -> Decision {
    if terraform_sensitive {
        return Decision::Refused("Not opened: this pane printed Terraform's secrets".into());
    }
    let trimmed = trimmed(text.unwrap_or(""));
    if trimmed.is_empty() {
        return Decision::Refused("Nothing in this pane yet".into());
    }
    Decision::Text(scrub(&trimmed))
}

/// Trailing blank lines (the screen below the prompt) and trailing spaces
/// dropped; a newline at the end.
pub fn trimmed(text: &str) -> String {
    let mut lines: Vec<&str> = text.split('\n').map(|line| line.trim_end_matches(' ')).collect();
    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    if lines.is_empty() { String::new() } else { lines.join("\n") + "\n" }
}
