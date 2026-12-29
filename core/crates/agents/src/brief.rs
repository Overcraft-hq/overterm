//! What a person hands an agent to look at: text that was selected, or what a page has put
//! together of something that went wrong, with the command that it came from and a question.
//! Whoever makes a [`Brief`] says only its own words. What is sent of it is
//! [`Brief::prompt`] alone, and that has gone through the one mask.

use std::path::PathBuf;

use overterm_masking::arguments::mask_arguments;
use overterm_masking::{MASK, scrub_printed, url};

/// More letters aren't sent at once.
pub const MOST: usize = crate::queue::LONGEST;

/// Programs that print what a cluster or a state holds. What is masked of that stays so.
const HOLD_SECRETS: &[&str] = &[
    "kubectl",
    "oc",
    "k9s",
    "stern",
    "helm",
    "terraform",
    "tofu",
    "terragrunt",
    "vault",
    "op",
    "sops",
];

/// The command that a text came from, as far as the shell said it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Came {
    pub line: String,
    /// None: it still runs, or the shell didn't say.
    pub exit: Option<i32>,
}

/// Something that goes along, and can be left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// What its box says: `Its last lines`.
    pub title: String,
    /// What is sent, with a heading of its own.
    pub text: String,
    pub is_on: bool,
}

impl Part {
    pub fn new(title: impl Into<String>, text: impl Into<String>) -> Self {
        Self { title: title.into(), text: text.into(), is_on: true }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Brief {
    /// What the text is, for the person: `12 selected lines`, `api, which failed`.
    pub subject: String,
    pub text: String,
    pub came: Option<Came>,
    pub parts: Vec<Part>,
    /// Typed already where the question is known: `Why does this fail?`
    pub question: String,
    /// A page put it together, the person didn't pick it. All that is sent is shown from the
    /// start, what is masked stays masked, and of a long text the start goes: what matters
    /// most is said first there.
    pub is_made: bool,
    /// Where a new agent starts. None: in the folder of the tab in front.
    pub folder: Option<PathBuf>,
    /// All that an agent of another checkout is told, where that is less.
    pub elsewhere: Option<String>,
}

/// What the person left of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct With {
    pub command: bool,
    pub exit: bool,
    /// What the mask took is sent as it was.
    pub unmasked: bool,
}

impl Default for With {
    fn default() -> Self {
        Self { command: true, exit: true, unmasked: false }
    }
}

/// What is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    pub text: String,
    /// So many values are masked in it, or would be.
    pub masked: usize,
    /// It isn't all there: more isn't sent at once.
    pub is_cut: bool,
}

impl Prompt {
    pub fn is_too_long(&self) -> bool {
        self.text.chars().count() > MOST
    }
}

impl Brief {
    /// Of what is selected in a terminal.
    pub fn selected(text: &str, came: Option<Came>) -> Self {
        let text = text.trim_matches('\n').trim_end();
        let programs = came.iter().flat_map(|it| overterm_command_line::commands(&it.line));
        let holds = programs.into_iter().any(|it| HOLD_SECRETS.contains(&it.tool.as_str()));
        let lines = text.lines().count();
        Self {
            subject: format!("{lines} selected line{}", if lines == 1 { "" } else { "s" }),
            text: if holds { masked(text) } else { text.to_owned() },
            came: came.map(|it| if holds { it.masked() } else { it }),
            ..Self::default()
        }
    }

    /// As one that works in another checkout is told it.
    pub fn told_elsewhere(&self) -> Option<Self> {
        let text = self.elsewhere.clone()?;
        Some(Self { text, came: None, parts: Vec::new(), ..self.clone() })
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }

    /// The question, the command, the text and the parts that are on, in this order.
    pub fn prompt(&self, question: &str, with: With) -> Prompt {
        let (clean, count) = self.put(question, with, true);
        if self.is_made {
            return Prompt { text: clean.0, masked: 0, is_cut: clean.1 };
        }
        let (text, is_cut) = match with.unmasked {
            true => self.put(question, with, false).0,
            false => clean,
        };
        Prompt { text, masked: count, is_cut }
    }

    /// Masked before anything of it is cut: half of a credential can't be told for one.
    fn put(&self, question: &str, with: With, masks: bool) -> ((String, bool), usize) {
        let mut count = 0;
        let mut keep = |before: &str, after: String| -> String {
            if !masks {
                return before.to_owned();
            }
            count += taken(before, &after);
            after
        };
        let command = self.came.as_ref().filter(|_| with.command).map(|it| {
            let exit = it.exit.filter(|it| with.exit && *it != 0);
            let exit = exit.map(|it| format!("   (exit {it})")).unwrap_or_default();
            format!("$ {}{exit}", keep(&it.line, it.clone().masked().line))
        });
        let mut clean = |text: &str| keep(text, masked(text));
        let question = clean(question.trim());
        let parts: Vec<_> = self.parts.iter().filter(|it| it.is_on).collect();
        // Half of it is for the parts, so that none crowds the text out.
        let each = MOST / 2 / parts.len().max(1);
        let mut is_cut = false;
        let mut fit = |text: String, most: usize, is_from_start: bool| {
            let (text, was_cut) =
                if is_from_start { first_lines(&text, most) } else { last_lines(&text, most) };
            is_cut |= was_cut;
            text
        };
        let parts: Vec<_> = parts.iter().map(|it| fit(clean(&it.text), each, false)).collect();
        let others = [Some(&question), command.as_ref()].into_iter().flatten().chain(&parts);
        // Two ends of lines between each.
        let taken: usize = others.map(|it| it.chars().count() + 2).sum();
        let most = MOST.saturating_sub(taken).max(MOST / 8);
        let text = fit(clean(&self.text), most, self.is_made);
        let all = [Some(question), command, Some(text)].into_iter().flatten().chain(parts);
        let all: Vec<_> = all.filter(|it| !it.trim().is_empty()).collect();
        ((all.join("\n\n"), is_cut), count)
    }
}

impl Came {
    fn masked(self) -> Self {
        let words: Vec<_> = self.line.split(' ').map(str::to_owned).collect();
        Self { line: masked(&mask_arguments(&words).join(" ")), ..self }
    }
}

fn masked(text: &str) -> String {
    scrub_printed(&url::without_credentials(text)).into_owned()
}

/// How many values are masked in `after` and weren't: also the sign-ins of addresses, which
/// go without a trace.
fn taken(before: &str, after: &str) -> usize {
    let more = |sign: &str| (before.matches(sign).count(), after.matches(sign).count());
    let ((had, has), (signed, signs)) = (more(MASK), more("@"));
    has.saturating_sub(had) + signed.saturating_sub(signs)
}

/// The whole lines it begins with.
fn first_lines(text: &str, most: usize) -> (String, bool) {
    let Some((end, _)) = text.char_indices().nth(most) else { return (text.to_owned(), false) };
    let start = &text[..end];
    let end = start.rfind('\n').unwrap_or(end);
    (start[..end].to_owned(), true)
}

/// The end of it, which is where a program says what went wrong, and whether that is less
/// than all.
fn last_lines(text: &str, most: usize) -> (String, bool) {
    let length = text.chars().count();
    if length <= most {
        return (text.to_owned(), false);
    }
    const SAYS: usize = 48;
    let skipped = length - most.saturating_sub(SAYS);
    let at = text.char_indices().nth(skipped).map_or(text.len(), |it| it.0);
    // From where a line begins, but for one that is as long as all of it.
    let rest = &text[at..];
    let rest = rest.split_once('\n').map(|it| it.1).filter(|it| !it.is_empty()).unwrap_or(rest);
    let left = text[..text.len() - rest.len()].lines().count();
    (format!("… {left} lines before this are left out\n{rest}"), true)
}

/// In a fence longer than any run of backticks in it.
pub fn fenced(text: &str) -> String {
    let runs = text.split(|it| it != '`').map(str::len);
    let fence = "`".repeat(runs.max().unwrap_or_default().max(2) + 1);
    format!("{fence}\n{}\n{fence}", text.trim_end_matches('\n'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn came(line: &str, exit: Option<i32>) -> Option<Came> {
        Some(Came { line: line.into(), exit })
    }

    #[test]
    fn the_question_the_command_and_the_text() {
        let mut brief =
            Brief::selected("\nerror: one\nerror: two  \n", came("cargo test", Some(101)));
        assert_eq!(brief.subject, "2 selected lines");
        brief.parts = vec![Part::new("Its file", "Its file:\nx"), Part::new("More", "more")];
        brief.parts[1].is_on = false;
        let prompt = brief.prompt(" Why? ", With::default());
        let all = "Why?\n\n$ cargo test   (exit 101)\n\nerror: one\nerror: two\n\nIts file:\nx";
        assert_eq!(prompt, Prompt { text: all.into(), masked: 0, is_cut: false });
        let with = With { exit: false, ..With::default() };
        assert!(brief.prompt("", with).text.starts_with("$ cargo test\n"));
        let with = With { command: false, ..With::default() };
        assert!(brief.prompt("", with).text.starts_with("error: one"));
        // That it went well is nothing to say, and that it runs still.
        for exit in [Some(0), None] {
            let brief = Brief::selected("x", came("ls", exit));
            assert_eq!(brief.prompt("", With::default()).text, "$ ls\n\nx");
        }
        assert!(Brief::selected(" \n ", None).is_empty());
    }

    #[test]
    fn a_credential_goes_only_by_the_persons_word() {
        let text = "DB_PASSWORD=hunter22hunter\nfetched https://me:s3cretword@example.com/x";
        let mut brief = Brief::selected(text, came("deploy --token abcd1234efgh", None));
        brief.parts = vec![Part::new("More", "api_key: zyxw9876vuts")];
        let secrets = ["hunter22", "s3cretword", "abcd1234", "zyxw9876", "q1w2e3r4"];
        let asks = "Is password=q1w2e3r4t5 wrong?";
        let prompt = brief.prompt(asks, With::default());
        for secret in secrets {
            assert!(!prompt.text.contains(secret), "{secret}: {}", prompt.text);
        }
        assert_eq!(prompt.masked, 5, "{}", prompt.text);
        let as_it_was = brief.prompt(asks, With { unmasked: true, ..With::default() });
        assert!(secrets.iter().all(|it| as_it_was.text.contains(it)));
        // It is still said how many there are.
        assert_eq!(as_it_was.masked, prompt.masked);
    }

    /// The cluster's own aren't the person's to send by one press.
    #[test]
    fn what_a_cluster_printed_stays_masked() {
        for line in ["kubectl get secret x -o yaml", "sudo /usr/bin/kubectl logs x", "tofu output"]
        {
            let brief = Brief::selected("password: hunter22hunter", came(line, Some(0)));
            let with = With { unmasked: true, ..With::default() };
            assert!(!brief.prompt("", with).text.contains("hunter22"), "{line}");
        }
    }

    #[test]
    fn of_what_is_too_long_the_end_goes() {
        let text: String = (0..2000).map(|it| format!("line {it}\n")).collect();
        let mut brief = Brief::selected(&text, came("make", Some(2)));
        brief.parts = vec![Part::new("Log", text.clone()), Part::new("Other", "short")];
        let prompt = brief.prompt("Why?", With::default());
        assert!(prompt.is_cut && !prompt.is_too_long(), "{}", prompt.text.chars().count());
        assert!(prompt.text.starts_with("Why?\n\n$ make   (exit 2)\n\n… "));
        assert_eq!(prompt.text.matches("line 1999").count(), 2);
        assert!(prompt.text.ends_with("short") && !prompt.text.contains("line 0\n"));
        // One line without an end, in letters of several bytes.
        let brief = Brief::selected(&"é".repeat(MOST * 2), None);
        assert!(!brief.prompt("", With::default()).is_too_long());
        // The question is the person's: it isn't cut, and the sheet says so.
        assert!(brief.prompt(&"why ".repeat(MOST), With::default()).is_too_long());
    }

    /// It is a page's text: what is in it isn't the person's to send unmasked, and what is
    /// wrong is said first in it.
    #[test]
    fn what_a_page_made_stays_masked_and_keeps_its_start() {
        let made = |text: String| Brief { text, is_made: true, ..Brief::default() };
        let secret = made("password: hunter22hunter".into());
        let prompt = secret.prompt("Why?", With { unmasked: true, ..With::default() });
        assert!(!prompt.text.contains("hunter22"), "{}", prompt.text);
        assert_eq!(prompt.masked, 0, "there is nothing to be asked about");
        let long = made((0..2000).map(|it| format!("line {it}\n")).collect());
        let prompt = long.prompt("Why?", With::default());
        assert!(prompt.is_cut && !prompt.is_too_long());
        assert!(prompt.text.starts_with("Why?\n\nline 0\nline 1\n"), "{}", prompt.text);
        assert!(!prompt.text.contains("line 1999"));
    }

    #[test]
    fn one_of_another_checkout_is_told_less() {
        let all = Brief { text: "all".into(), is_made: true, ..Brief::default() };
        assert_eq!(all.told_elsewhere(), None);
        let parts = vec![Part::new("Its children", "children")];
        let some = Brief { elsewhere: Some("its name".into()), parts, ..all };
        let told = some.told_elsewhere().unwrap();
        assert_eq!(told.prompt("Why?", With::default()).text, "Why?\n\nits name");
    }

    #[test]
    fn a_fence_holds_what_has_one() {
        assert_eq!(fenced("a\n"), "```\na\n```");
        assert_eq!(fenced("```\na\n```"), "````\n```\na\n```\n````");
    }
}
