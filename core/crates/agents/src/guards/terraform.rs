//! What an agent is held off from in a checkout with a root that the person has marked as
//! production: what changes things there, or a state. Whether a checkout is one
//! `overterm-terraform-agents` says.
//!
//! A plan stays the agent's, and so does all that only looks. `state` goes whole, `list`
//! and `show` with it, for those print what is in a state; the agent reads one by
//! Overterm's tools. `test` makes real things where a provider isn't mocked.
//!
//! *Refused though it does nothing* is a command that only speaks of one: `grep -rn
//! 'terraform apply' docs`. A pattern can't tell `aws-vault exec prod -- terraform apply`
//! from it.

use crate::denials::{Guard, Refused};

/// Terraform's, OpenTofu's and Terragrunt's.
const WRITES: [&str; 10] = [
    "apply",
    "destroy",
    "force-unlock",
    "import",
    "refresh",
    "state",
    "taint",
    "test",
    "untaint",
    "workspace delete",
];

/// Terragrunt's own.
const TERRAGRUNTS: [&str; 5] =
    ["apply-all", "backend bootstrap", "backend delete", "backend migrate", "destroy-all"];

/// These write wherever they stand: nobody is asked, or a state goes to another backend.
/// With one `-` or two.
const FLAGS: [&str; 3] = ["-auto-approve", "-force-copy", "-migrate-state"];

/// The programs, what they have before the word, and their words. Terraform has only flags
/// there, so `terraform workspace select test` stays; Terragrunt has `run --all`.
fn programs() -> [(&'static str, &'static str, Vec<&'static str>); 3] {
    let terragrunts = WRITES.into_iter().chain(TERRAGRUNTS).collect();
    [
        ("terraform", "-*", WRITES.into()),
        ("tofu", "-*", WRITES.into()),
        ("terragrunt", "*", terragrunts),
    ]
}

/// Terraform's writes, for one start.
pub fn terraform() -> Guard {
    let mut claude = Vec::new();
    let mut opencode = Vec::new();
    for (program, before, writes) in programs() {
        for write in writes {
            // The form that Claude Code's documentation has.
            claude.push(format!("{program} {write}:*"));
            // In a folder, after a variable or a program that runs it: the `*`.
            opencode.extend(["", " *"].iter().flat_map(|after| {
                [
                    format!("*{program} {write}{after}"),
                    format!("*{program} {before} {write}{after}"),
                ]
            }));
        }
        opencode.extend(FLAGS.map(|flag| format!("*{program} *{flag}*")));
    }
    claude.extend(opencode.iter().cloned());
    Guard {
        name: "terraform",
        what: "Terraform's writes".into(),
        claude: claude.into_iter().map(|rule| format!("Bash({rule})")).collect(),
        opencode,
        gemini: gemini(),
    }
}

/// Gemini CLI tries these on the command as a string of JSON's.
fn gemini() -> Vec<Refused> {
    /// Anything inside that string, and what may be before a program's name.
    const BEFORE: &str = r#"((\\.|[^"\\])*(\\.|[^"\\a-zA-Z0-9_-]))?"#;
    /// Words of one command.
    const WORDS: &str = r#"(\\.|[^"\\;&|])*"#;
    /// Where a word ends.
    const END: &str = "([^a-zA-Z0-9_-]|$)";
    let either = |words: &[&str]| words.join("|").replace(' ', " +");
    let terragrunts: Vec<&str> = WRITES.into_iter().chain(TERRAGRUNTS).collect();
    vec![
        Refused::Expression(format!(
            "{BEFORE}(terraform|tofu)( +-{WORDS})? +({}){END}",
            either(&WRITES)
        )),
        Refused::Expression(format!(
            "{BEFORE}terragrunt( +{WORDS})? +({}){END}",
            either(&terragrunts)
        )),
        Refused::Expression(format!(
            "{BEFORE}(terraform|tofu|terragrunt) {WORDS}({}){END}",
            either(&FLAGS)
        )),
    ]
}
