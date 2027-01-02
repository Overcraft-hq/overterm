//! The commands a command runs behind, and how each reads the words between.

/// How a wrapper reads the words between it and the command it runs.
#[derive(Clone, Copy)]
pub(crate) struct Wrapper {
    /// Options that take the next word as their value (`sudo -u root`,
    /// `watch -n 2`): that word is the option's, not the command.
    pub valued: &'static [&'static str],
    /// What makes it a wrapper (`aws-vault exec`, `op run`); with any other
    /// (`op read`, `mise install`) the wrapper's word is itself the command.
    pub subcommands: &'static [&'static str],
    pub positionals: Positionals,
    /// Options whose value is a command line a shell runs (`doppler run
    /// --command '…'`): read as a line of its own.
    pub lines: &'static [&'static str],
    /// Options whose value is split into words that take its place (`env -S
    /// 'terraform apply'`).
    pub splits: &'static [&'static str],
    /// Runs the rest through `sh -c`, joined by spaces (`watch`): one quoted
    /// word (`watch 'terraform plan'`) is a line of its own.
    pub via_shell: bool,
}

/// Words of its own before the command: `timeout 600`, `direnv exec .`.
#[derive(Clone, Copy)]
pub(crate) enum Positionals {
    Count(usize),
    /// `mise exec terraform@1.9 -- terraform`.
    UntilDashes,
}

const PLAIN: Wrapper = Wrapper {
    valued: &[],
    subcommands: &[],
    positionals: Positionals::Count(0),
    lines: &[],
    splits: &[],
    via_shell: false,
};

pub(crate) fn wrapper(word: &str) -> Option<Wrapper> {
    let options = |valued| Wrapper { valued, ..PLAIN };
    Some(match word {
        "command" | "nohup" | "noglob" | "nocorrect" | "builtin" => PLAIN,
        "eval" => Wrapper { via_shell: true, ..PLAIN },
        "sudo" => options(&[
            "-u",
            "-g",
            "-C",
            "-D",
            "-h",
            "-p",
            "-r",
            "-t",
            "-U",
            "-T",
            "-R",
            "--user",
            "--group",
            "--close-from",
            "--chdir",
            "--host",
            "--prompt",
            "--role",
            "--type",
            "--other-user",
            "--command-timeout",
            "--chroot",
        ]),
        "doas" => options(&["-u", "-C"]),
        "time" => options(&["-f", "-o", "--format", "--output"]),
        "caffeinate" => options(&["-t", "-w"]),
        "exec" => options(&["-a"]),
        "nice" => options(&["-n", "--adjustment"]),
        "xargs" => options(&[
            "-I",
            "-L",
            "-n",
            "-P",
            "-s",
            "-E",
            "-d",
            "-a",
            "-J",
            "-R",
            "-S",
            "--max-args",
            "--max-procs",
            "--delimiter",
            "--arg-file",
            "--max-lines",
            "--replace",
            "--eof",
            "--max-chars",
        ]),
        "env" => Wrapper {
            splits: &["-S", "--split-string"],
            ..options(&["-u", "-C", "-P", "--unset", "--chdir"])
        },
        "watch" => Wrapper { via_shell: true, ..options(&["-n", "--interval", "-q", "--equexit"]) },
        "timeout" => Wrapper {
            positionals: Positionals::Count(1),
            ..options(&["-s", "--signal", "-k", "--kill-after"])
        },
        "aws-vault" => Wrapper {
            subcommands: &["exec"],
            positionals: Positionals::Count(1),
            ..options(&[
                "-d",
                "--duration",
                "-t",
                "--mfa-token",
                "--region",
                "--prompt",
                "--backend",
                "--keychain",
                "--config",
            ])
        },
        "op" => Wrapper {
            subcommands: &["run"],
            ..options(&[
                "--env-file",
                "--account",
                "--cache",
                "--config",
                "--encoding",
                "--session",
            ])
        },
        "doppler" => Wrapper {
            subcommands: &["run"],
            lines: &["--command"],
            ..options(&[
                "-p",
                "--project",
                "-c",
                "--config",
                "--token",
                "--scope",
                "--configuration",
                "--mount",
                "--fallback",
                "--name-transformer",
            ])
        },
        "mise" => Wrapper {
            subcommands: &["exec", "x"],
            positionals: Positionals::UntilDashes,
            lines: &["-c", "--command"],
            ..options(&["-j", "--jobs", "-C", "--cd", "-E", "--env"])
        },
        "chamber" => Wrapper {
            subcommands: &["exec"],
            positionals: Positionals::UntilDashes,
            ..options(&[
                "-b",
                "--backend",
                "-r",
                "--retries",
                "--min-throttle-delay",
                "--retry-mode",
                "--backend-s3-bucket",
                "--kms-key-alias",
            ])
        },
        "asdf" => Wrapper { subcommands: &["exec"], ..PLAIN },
        "direnv" => Wrapper { subcommands: &["exec"], positionals: Positionals::Count(1), ..PLAIN },
        _ => return None,
    })
}

/// What makes `find` run the words after it, up to a `;` or a `+`.
pub(crate) const FIND_RUNS: &[&str] = &["-exec", "-execdir", "-ok", "-okdir"];

/// The shells whose `-c` string is read as a line of its own.
pub(crate) const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh", "fish"];

/// Reserved words before a command (`if terraform plan; then terraform apply;
/// fi`, `{ terraform apply; }`, `! terraform …`): skipped.
pub(crate) const LEADING: &[&str] =
    &["if", "then", "elif", "else", "do", "while", "until", "{", "!", "coproc"];

/// Reserved words that begin a segment with no command in it: a closer
/// (`fi`), or a header whose words aren't one (`for x in a b`, `[[ … ]]`).
pub(crate) const COMMANDLESS: &[&str] =
    &["fi", "done", "esac", "}", "for", "case", "select", "function", "[[", "]]"];
