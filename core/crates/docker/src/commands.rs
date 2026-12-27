//! What goes to a terminal tab: words quoted for the person's shell.

/// A word as zsh reads it back: as it is when it's plain, else in single
/// quotes, a control character never raw.
pub fn quote(word: &str) -> String {
    let plain = |it: char| it.is_alphanumeric() || "-_./:=@%+,".contains(it);
    if !word.is_empty() && word.chars().all(plain) {
        return word.to_owned();
    }
    if overterm_command_line::quote::has_control(word) {
        return overterm_command_line::quote::ansi_c(word);
    }
    format!("'{}'", word.replace('\'', r"'\''"))
}
