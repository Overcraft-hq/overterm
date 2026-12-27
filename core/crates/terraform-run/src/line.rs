//! The command lines there are.

use std::time::Duration;

use crate::environment::Purpose;

/// One of terraform's short command lines. There are these, a plan's and init's
/// ([`crate::ask`]), and no others: what somebody types or an agent asks for has no way
/// in.
///
/// It runs in the folder it is about, never with `-chdir`: a diagnostic names its file
/// from there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Line {
    /// Formats what it reads on its input. It writes no file.
    Format,
    /// Names the files that aren't formatted, and leaves them so.
    CheckFormat {
        /// In the folders below too, but for hidden ones.
        below: bool,
    },
    /// Starts the providers. It takes no lock and reads no state.
    Validate,
    Version,
    /// Asks the backend which workspaces it has. It takes no lock.
    Workspaces,
}

impl Line {
    pub(crate) fn arguments(self) -> &'static [&'static str] {
        match self {
            Self::Format => &["fmt", "-no-color", "-"],
            Self::CheckFormat { below: false } => &["fmt", "-check", "-list=true", "-no-color"],
            Self::CheckFormat { below: true } => {
                &["fmt", "-check", "-list=true", "-no-color", "-recursive"]
            }
            Self::Validate => &["validate", "-json", "-no-color"],
            Self::Version => &["version", "-json"],
            Self::Workspaces => &["workspace", "list"],
        }
    }

    /// As an error names it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Format | Self::CheckFormat { .. } => "terraform fmt",
            Self::Validate => "terraform validate",
            Self::Version => "terraform version",
            Self::Workspaces => "terraform workspace list",
        }
    }

    pub(crate) fn purpose(self) -> Purpose<'static> {
        match self {
            Self::Format | Self::CheckFormat { .. } | Self::Validate | Self::Version => {
                Purpose::Reading
            }
            Self::Workspaces => Purpose::Reaching { workspace: None },
        }
    }

    pub(crate) fn time(self) -> Duration {
        Duration::from_secs(match self {
            Self::Version => 15,
            Self::Format | Self::CheckFormat { .. } | Self::Validate => 30,
            Self::Workspaces => 60,
        })
    }

    /// How much of what it says is read.
    pub(crate) fn most(self) -> usize {
        match self {
            Self::Format => 4 << 20,
            Self::CheckFormat { .. } | Self::Workspaces => 1 << 20,
            Self::Validate => 8 << 20,
            Self::Version => 64 << 10,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One added is looked at here.
    #[test]
    fn every_line_there_is() {
        let every = [
            (Line::Format, "fmt -no-color -"),
            (Line::CheckFormat { below: false }, "fmt -check -list=true -no-color"),
            (Line::CheckFormat { below: true }, "fmt -check -list=true -no-color -recursive"),
            (Line::Validate, "validate -json -no-color"),
            (Line::Version, "version -json"),
            (Line::Workspaces, "workspace list"),
        ];
        for (line, words) in every {
            assert_eq!(line.arguments().join(" "), words);
            let is_reading = line.purpose() == Purpose::Reading;
            assert_eq!(is_reading, line != Line::Workspaces, "{words}");
            let is_ours = overterm_terraform::command::command(&format!("terraform {words}"));
            assert!(!is_ours.unwrap().is_write(), "{words}");
        }
    }
}
