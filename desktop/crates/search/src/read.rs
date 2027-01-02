//! What ⌘F asks git of a checkout (Swift's `CheckoutSearch.listing` and
//! `search`): its files, and the lines that hold a query. Each run on the
//! runner's threads, bounded, and stopped once it is no longer wanted.

use std::path::Path;

use overterm_git::program::Git;
use overterm_platform::process::{Environment, Exit, Keep, Processes, Runner, Stopped};
use overterm_search::checkout::{
    self, ContentMatch, Found, Limits, Options, collect, grep_arguments, parse_grep, regex_refusal,
    stopped_output,
};

/// What git said of a checkout's files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Listing {
    /// Tracked and untracked but not ignored, sorted: none in an empty one.
    Files(Vec<String>),
    NotACheckout,
    /// git failed otherwise: a timeout, a broken repository.
    Failed,
}

/// git, and the threads it runs on.
#[derive(Clone)]
pub struct Reader {
    git: Git,
    runner: Runner,
}

impl Reader {
    /// None where there is no git.
    pub fn new(processes: &Processes, environment: &Environment) -> Option<Self> {
        let git = Git::new(processes, environment)?;
        Some(Self { git, runner: Runner::new(processes, 2) })
    }

    pub async fn listing(&self, root: &Path) -> Listing {
        let arguments = ["ls-files", "-z", "--cached", "--others", "--exclude-standard"];
        let ended = self.runner.run(self.git.read(root, &arguments)).await;
        match overterm_git::program::answer(&arguments, ended) {
            Ok(said) => {
                let mut files: Vec<String> =
                    said.text.split('\0').filter(|it| !it.is_empty()).map(str::to_owned).collect();
                files.sort();
                files.dedup();
                Listing::Files(files)
            }
            Err(overterm_git::program::GitError::Failed { stderr, .. })
                if stderr.contains("not a git repository") =>
            {
                Listing::NotACheckout
            }
            Err(_) => Listing::Failed,
        }
    }

    /// The lines that hold `query`, a few a file: git is asked for one more a
    /// file than is kept, so that a file with more says so, and stopped once
    /// it printed `limits.output`. Under two characters, nothing.
    pub async fn search(
        &self,
        root: &Path,
        query: &str,
        limits: Limits,
        options: Options,
    ) -> Found<ContentMatch> {
        if query.chars().count() < 2 {
            return Found::nothing();
        }
        let arguments = grep_arguments(query, options, limits.per_file);
        let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let run = self.git.read(root, &words).keep_stdout(Keep::FirstThenStop(limits.output));
        let Ok(ended) = self.runner.run(run).await else { return Found::failure() };
        let output = String::from_utf8_lossy(&ended.stdout);
        let stopped_here = matches!(ended.stopped, Some(Stopped::HadEnough)) || ended.stdout_cut;
        // Stopped by us, it ends by a signal: what it printed is all there is.
        let fine = matches!(ended.exit, Exit::Code(0 | 1)) && ended.stopped.is_none();
        if !fine && !stopped_here {
            if matches!(ended.stopped, Some(Stopped::TimedOut)) {
                return Found::failure();
            }
            if options.regex {
                let stderr = String::from_utf8_lossy(&ended.stderr);
                return Found { refused: regex_refusal(&stderr), ..Found::failure() };
            }
            return Found::failure();
        }
        let (stopped, output) = stopped_output(&output, limits.output);
        collect(&parse_grep(output), limits.per_file, limits.lines, stopped || stopped_here)
    }
}

/// How many times the terminal holds `needle`, as Ghostty's own search finds it: a to z
/// in either case, every other letter as it is written, never across lines.
pub fn count_in(text: &str, needle: &str) -> usize {
    let needle = needle.to_ascii_lowercase();
    if needle.is_empty() {
        return 0;
    }
    text.lines().map(|line| line.to_ascii_lowercase().matches(needle.as_str()).count()).sum()
}

/// The limits the scope reads by.
pub fn limits_for(wide: bool) -> Limits {
    if wide { checkout::Limits::WIDE } else { checkout::Limits::ALL }
}

#[cfg(test)]
mod tests {
    use super::count_in;

    #[test]
    fn a_count_is_by_line_and_ascii_case() {
        assert_eq!(count_in("Error here\nan error, ERROR\n", "error"), 3);
        assert_eq!(count_in("ab\nb", "ab\nb"), 0);
        assert_eq!(count_in("İstanbul", "i"), 0);
        assert_eq!(count_in("anything", ""), 0);
    }
}
