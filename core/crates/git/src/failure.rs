//! A git command's failure as a person reads it (Swift's `GitFailure`): the
//! common ones recognised in git's own words and said plainly, each with the
//! next steps that fit it — never git's text alone.

use unicode_segmentation::UnicodeSegmentation;

/// What git or ssh wanted to ask a person, with nobody to ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prompt {
    /// An SSH key's passphrase, with no ssh-agent holding the key.
    Passphrase,
    /// An HTTPS remote's user name and password (or token).
    Password,
    /// ssh's "are you sure you want to continue connecting".
    HostKey,
}

impl Prompt {
    pub fn name(self) -> &'static str {
        match self {
            Prompt::Passphrase => "passphrase",
            Prompt::Password => "password",
            Prompt::HostKey => "hostKey",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitFailure {
    /// A push refused: the remote has commits this branch doesn't.
    RemoteAhead,
    /// A force push with a lease refused: someone pushed since the last fetch.
    LeaseStale,
    /// A pull that can't fast-forward and was given no way to reconcile.
    Diverged,
    NoUpstream,
    /// The remote refused who we are.
    Authentication,
    /// git or ssh wanted to ask, and the app's git has nobody to ask:
    /// Overterm never asks for the secret itself.
    NeedsTerminal(Prompt),
    /// A hook said no: its name, as git said it.
    Hook(String),
    /// Local changes a pull, a switch or a merge would overwrite.
    LocalChanges,
    Other,
}

/// What can be done next, from the failure's window, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    PullThenPush,
    PullRebaseThenPush,
    /// Always asked, naming the branch.
    ForcePushWithLease,
    PullRebase,
    PullMerge,
    Publish,
    Stash,
    /// The same command typed in a new terminal tab, Return left to the person.
    RunInTerminal,
}

impl Next {
    pub fn title(self) -> &'static str {
        match self {
            Next::PullThenPush => "Pull then Push",
            Next::PullRebaseThenPush => "Pull with Rebase then Push",
            Next::ForcePushWithLease => "Force Push with Lease…",
            Next::PullRebase => "Pull with Rebase",
            Next::PullMerge => "Pull with Merge",
            Next::Publish => "Publish",
            Next::Stash => "Stash Changes…",
            Next::RunInTerminal => "Run in a Terminal Tab",
        }
    }
}

impl GitFailure {
    /// What git's stderr says it was. Case aside; the most specific first.
    pub fn read(stderr: &str) -> GitFailure {
        let text = stderr.to_lowercase();
        let has = |any: &[&str]| any.iter().any(|it| text.contains(it));
        if has(&[
            "hook declined",
            "pre-push hook",
            "pre-receive hook declined",
            "pre-commit hook",
            "commit-msg hook",
        ]) {
            let name =
                ["pre-push", "pre-receive", "pre-commit", "commit-msg", "update", "post-receive"]
                    .into_iter()
                    .find(|name| text.contains(&format!("{name} hook")));
            return GitFailure::Hook(name.unwrap_or("a hook").to_owned());
        }
        // Before authentication: these end in "could not read from remote repository" too.
        if has(&["host key verification failed"]) {
            return GitFailure::NeedsTerminal(Prompt::HostKey);
        }
        if has(&["read_passphrase", "can't open /dev/tty", "enter passphrase for"]) {
            return GitFailure::NeedsTerminal(Prompt::Passphrase);
        }
        if has(&[
            "terminal prompts disabled",
            "could not read username",
            "could not read password",
            "unable to read askpass response",
        ]) {
            return GitFailure::NeedsTerminal(Prompt::Password);
        }
        if has(&[
            "authentication failed",
            "permission denied (publickey",
            "the requested url returned error: 403",
            "invalid username or password",
            "repository not found",
            "could not read from remote repository",
        ]) {
            return GitFailure::Authentication;
        }
        if has(&["(stale info)"]) {
            return GitFailure::LeaseStale;
        }
        if has(&[
            "updates were rejected because the remote contains work",
            "(fetch first)",
            "non-fast-forward",
            "updates were rejected because the tip of your current branch is behind",
        ]) {
            return GitFailure::RemoteAhead;
        }
        if has(&[
            "need to specify how to reconcile divergent branches",
            "not possible to fast-forward",
            "have diverged",
        ]) {
            return GitFailure::Diverged;
        }
        if has(&[
            "has no upstream branch",
            "there is no tracking information for the current branch",
        ]) {
            return GitFailure::NoUpstream;
        }
        if has(&["would be overwritten by", "please commit your changes or stash them"]) {
            return GitFailure::LocalChanges;
        }
        GitFailure::Other
    }

    /// Swift's case, as the answers name it.
    pub fn name(&self) -> String {
        match self {
            GitFailure::RemoteAhead => "remoteAhead".to_owned(),
            GitFailure::LeaseStale => "leaseStale".to_owned(),
            GitFailure::Diverged => "diverged".to_owned(),
            GitFailure::NoUpstream => "noUpstream".to_owned(),
            GitFailure::Authentication => "authentication".to_owned(),
            GitFailure::NeedsTerminal(prompt) => format!("needsTerminal.{}", prompt.name()),
            GitFailure::Hook(hook) => format!("hook.{hook}"),
            GitFailure::LocalChanges => "localChanges".to_owned(),
            GitFailure::Other => "other".to_owned(),
        }
    }

    /// The sentence said in its place: what happened, in plain words.
    pub fn sentence(&self, branch: Option<&str>) -> String {
        let name = branch.unwrap_or("This branch");
        match self {
            GitFailure::RemoteAhead => format!("{name} on the remote has commits that aren't here: pull them first, then push — or replace the remote's with yours."),
            GitFailure::LeaseStale => format!("Someone pushed to {name} since this checkout last fetched it: nothing was replaced. Fetch, look at what they pushed, then decide."),
            GitFailure::Diverged => format!("{name} and its upstream have each moved on: merge theirs into yours, or replay yours on top of theirs (rebase)."),
            GitFailure::NoUpstream => format!("{name} tracks no branch on a remote yet: publish it to set one."),
            GitFailure::Authentication => "The remote refused the credentials: sign in again (gh auth login), or check the SSH key or token git uses for it.".to_owned(),
            GitFailure::NeedsTerminal(Prompt::Passphrase) => "The SSH key needs its passphrase, and git run from here has no way to ask for it — Overterm never asks for one itself. Run the command in a terminal tab and type the passphrase there, or add the key to ssh-agent (ssh-add --apple-use-keychain) so it isn't asked again.".to_owned(),
            GitFailure::NeedsTerminal(Prompt::Password) => "The remote asked for a user name and password (or a token), and git run from here has no way to ask — Overterm never asks for one itself. Run the command in a terminal tab and sign in there, or set up a credential helper (gh auth setup-git for GitHub) so it isn't asked again.".to_owned(),
            GitFailure::NeedsTerminal(Prompt::HostKey) => "ssh doesn't know this host yet and wants its key confirmed, which git run from here can't ask. Run the command in a terminal tab and check the fingerprint there.".to_owned(),
            GitFailure::Hook(hook) => format!("The {hook} hook stopped it: what it said is below. Fix that, or run it again once the hook passes."),
            GitFailure::LocalChanges => "Uncommitted changes would be overwritten: commit or stash them first.".to_owned(),
            GitFailure::Other => "git said:".to_owned(),
        }
    }

    /// The next steps a failed `push` or `pull` offers. A force push is
    /// never offered on the default branch, nor on a detached HEAD.
    /// `network`: a command that reached a remote may be run again in a
    /// terminal tab.
    pub fn next(
        &self,
        pushing: bool,
        branch: Option<&str>,
        is_default: bool,
        network: bool,
    ) -> Vec<Next> {
        match self {
            GitFailure::NeedsTerminal(_) | GitFailure::Authentication => {
                if network {
                    vec![Next::RunInTerminal]
                } else {
                    Vec::new()
                }
            }
            GitFailure::RemoteAhead if pushing => {
                let mut steps = vec![Next::PullThenPush, Next::PullRebaseThenPush];
                if branch.is_some() && !is_default {
                    steps.push(Next::ForcePushWithLease);
                }
                steps
            }
            GitFailure::Diverged => vec![Next::PullRebase, Next::PullMerge],
            GitFailure::NoUpstream if branch.is_some() => vec![Next::Publish],
            GitFailure::LocalChanges => vec![Next::Stash],
            _ => Vec::new(),
        }
    }
}

/// git's own words, the end of them, bounded.
pub fn excerpt(stderr: &str, lines: usize, characters: usize) -> String {
    let all: Vec<&str> = crate::lines(stderr).into_iter().filter(|it| !it.is_empty()).collect();
    let kept = all[all.len().saturating_sub(lines)..].join("\n");
    let count = kept.graphemes(true).count();
    if count > characters {
        let tail: String = kept.graphemes(true).skip(count - characters).collect();
        return format!("…{tail}");
    }
    kept
}

/// Foundation's `CharacterSet.alphanumerics`: letters, marks and digits.
fn is_alphanumeric(c: char) -> bool {
    c.is_alphanumeric()
        || matches!(c, '\u{300}'..='\u{36F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}' | '\u{20D0}'..='\u{20FF}' | '\u{FE20}'..='\u{FE2F}')
}

fn quoted(word: &str) -> String {
    if !word.is_empty() && word.chars().all(|c| is_alphanumeric(c) || "-_./:@=+,%".contains(c)) {
        return word.to_owned();
    }
    if overterm_command_line::quote::has_control(word) {
        return overterm_command_line::quote::ansi_c(word);
    }
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// The line typed in a terminal tab for `arguments`: `git` and each word
/// quoted for zsh and bash, never a control character raw.
pub fn terminal_line(arguments: &[String]) -> String {
    std::iter::once("git".to_owned())
        .chain(arguments.iter().map(|it| quoted(it)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A force push with a lease on the remote's branch as last fetched.
pub fn force_push_arguments(remote: &str, branch: &str, target: &str) -> Vec<String> {
    vec![
        "push".to_owned(),
        format!("--force-with-lease={target}:refs/remotes/{remote}/{target}"),
        remote.to_owned(),
        format!("{branch}:{target}"),
    ]
}

/// A branch a force push may never take without a second look: the default
/// branch, by name when nothing better is known.
pub fn is_default(branch: Option<&str>, default_branch: Option<&str>) -> bool {
    let Some(branch) = branch else { return false };
    match default_branch {
        Some(default_branch) => {
            let short =
                default_branch.split('/').rfind(|it| !it.is_empty()).unwrap_or(default_branch);
            branch == default_branch || branch == short
        }
        None => ["main", "master", "trunk", "develop"].contains(&branch),
    }
}
