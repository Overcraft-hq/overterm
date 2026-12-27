//! What the settings say in the window's corner.

pub(super) const TITLE: &str = "Security settings were changed outside Overterm";
pub(super) const KEEP: &str = "Keep";
pub(super) const TAKE_BACK: &str = "Take Back";
pub(super) const NEXT: &str = "Next";

const FIRST: &str = "Until you say so, what was set before holds.";

/// What a page has: so many rows of so many letters, all of them on the screen
/// in the smallest window.
const ROWS: usize = 7;
const LETTERS: usize = 40;

/// What is wrong with the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Fault {
    pub words: String,
    pub line: Option<usize>,
    /// It may only be half written.
    pub may_pass: bool,
}

impl Fault {
    /// None: all of it holds.
    pub fn of(problems: &[String]) -> Option<Self> {
        let (first, others) = problems.split_first()?;
        // The fault itself, which ends with its line.
        let whole = first.contains("doesn't parse").then(|| first.split_once("until it does: "));
        if let Some((_, why)) = whole.flatten() {
            let line = why.rsplit_once(" on line ").and_then(|(_, line)| line.parse().ok());
            let words = format!("It can't be read: {why}. What was set before holds until then.");
            return Some(Self { words, line, may_pass: true });
        }
        let more = match others.len() {
            0 => String::new(),
            1 => " And one more.".into(),
            count => format!(" And {count} more."),
        };
        Some(Self { words: format!("{first}{more}"), line: None, may_pass: true })
    }

    /// Their theme would be gone and nobody would say why.
    pub fn no_theme(key: &str, line: Option<usize>) -> Self {
        let words = format!(
            "{key} names a file, and a theme goes by its name here. Put the file into Ghostty's \
             folder of themes and write its name."
        );
        Self { words, line, may_pass: false }
    }

    /// Whoever acts for the person does as if anything might be marked, which they would
    /// wonder about.
    pub fn odd_mark(why: &str) -> Self {
        let words = format!(
            "What you marked as production can't be told: {why}. Until it can, agents have none \
             of Terraform's tools and are started without its writes."
        );
        Self { words, line: None, may_pass: true }
    }

    pub fn unread(why: &str) -> Self {
        let words = format!("Not taken: {why}. What was set before holds.");
        Self { words, line: None, may_pass: true }
    }

    pub fn unwritten(why: &str) -> Self {
        Self { words: format!("It couldn't be changed: {why}."), line: None, may_pass: false }
    }
}

fn rows(line: &str) -> usize {
    line.chars().count().div_ceil(LETTERS).max(1)
}

/// The lines in as many pages as show all of them, none cut.
pub(super) fn pages(lines: &[String]) -> Vec<String> {
    let mut pages = vec![vec![FIRST.to_owned()]];
    let mut left = ROWS - rows(FIRST);
    for line in lines {
        let letters: Vec<char> = line.chars().collect();
        for part in letters.chunks(ROWS * LETTERS) {
            let part: String = part.iter().collect();
            if rows(&part) > left {
                pages.push(Vec::new());
                left = ROWS;
            }
            left -= rows(&part);
            pages.last_mut().expect("there is a first").push(part);
        }
    }
    let count = pages.len();
    let said = pages.into_iter().enumerate().map(|(at, lines)| {
        let which = if count > 1 { format!("{} of {count}. ", at + 1) } else { String::new() };
        which + &lines.join("\n")
    });
    said.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fault_says_its_line() {
        let parse = "settings.json doesn't parse, so none of it applies until it does: \
                     a name without a value on line 12";
        let fault = Fault::of(&[parse.into()]).unwrap();
        assert_eq!(fault.line, Some(12));
        assert!(fault.words.contains("a name without a value on line 12."), "{}", fault.words);
        let two = Fault::of(&["editor.tabSize: 1 to 16.".into(), "x.y is no setting.".into()]);
        assert_eq!(two.unwrap().words, "editor.tabSize: 1 to 16. And one more.");
        assert_eq!(Fault::of(&[]), None);
    }

    /// Whoever wrote the file may write as much as he likes: every letter of it is
    /// on some page.
    #[test]
    fn nothing_is_left_out_of_the_pages() {
        let short = pages(&["terraform.enabled: now false (was true)".into()]);
        assert_eq!(short, [format!("{FIRST}\nterraform.enabled: now false (was true)")]);
        let long = format!("kubernetes.agentWrites: adds \"{}\"", "ş".repeat(900));
        let many: Vec<String> = (0..20).map(|it| format!("a name {it}")).chain([long]).collect();
        let pages = pages(&many);
        assert!(pages.len() > 4, "{}", pages.len());
        for page in &pages {
            assert!(page.lines().map(rows).sum::<usize>() <= ROWS + 1, "{page}");
        }
        let count = pages.len();
        let whole: String = pages
            .iter()
            .enumerate()
            .map(|(at, page)| page.strip_prefix(&format!("{} of {count}. ", at + 1)).unwrap())
            .collect::<Vec<_>>()
            .join("\n");
        let letters = |text: &str| text.replace('\n', "");
        assert_eq!(letters(&whole), letters(&format!("{FIRST}{}", many.concat())));
    }
}
