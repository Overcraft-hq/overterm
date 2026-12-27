//! A process's command line. It may hold passwords, so the words as the
//! system gave them ([`RawArguments`]) have no way out of this crate but
//! through a [`Masker`], which makes a [`Command`] of them.

use std::fmt;

use overterm_terraform::command as terraform;
use zeroize::Zeroizing;

use crate::agent::Agent;
use crate::ports::Forwards;
use crate::text::file_name;

/// What hides the secrets in other programs' text. Activity can't be made
/// without one.
pub trait Masker: Send + Sync {
    /// A command's words, with what is secret in them hidden: the value of
    /// `--password`, of `KEY=…`, of what a program takes in a place of its
    /// own (`mysql -p…`). A word may be a whole line, as after `sh -c` or in
    /// a tab's title, and is gone through as one. As many words as were
    /// given.
    fn words(&self, words: &[String]) -> Vec<String>;

    /// Any text, with the credentials in it hidden: a URL's password, a
    /// token, a key.
    fn text(&self, text: &str) -> String;
}

/// A command line as the system has it. Only [`Command::masked`] reads it,
/// and nothing prints it.
pub struct RawArguments {
    words: Zeroizing<Vec<String>>,
    cut: bool,
    title: bool,
}

/// No longer command line is read: a process may have megabytes of it.
pub const LONGEST: usize = 64 * 1024;

impl RawArguments {
    /// For a [`System`](crate::system::System) to hand over.
    pub fn new(words: Vec<String>) -> Self {
        Self { words: Zeroizing::new(words), cut: false, title: false }
    }

    /// There was more than was read. A word cut in two is left out by who
    /// reads: half a password is none that a masker knows.
    pub fn cut(mut self, cut: bool) -> Self {
        self.cut = cut;
        self
    }

    /// The one word is a title that the program wrote over its arguments.
    pub fn title(mut self, title: bool) -> Self {
        self.title = title;
        self
    }

    /// What it has Terraform do, if it is one: read of the words as they are, and only
    /// what names a place is kept. `program` is what the system calls it, whatever its
    /// first word says.
    pub(crate) fn terraform(&self, program: &str) -> Option<terraform::Command> {
        terraform::of_process(&self.words).or_else(|| {
            let rest = self.words.iter().skip(1).cloned();
            let words = std::iter::once(program.to_owned()).chain(rest).collect::<Vec<_>>();
            terraform::of_process(&Zeroizing::new(words))
        })
    }

    /// Words with a NUL after each, as Linux keeps them, up to [`LONGEST`].
    #[cfg(any(target_os = "linux", test))]
    pub(crate) fn split(bytes: &[u8], longer: bool) -> Self {
        let mut words: Vec<String> = Vec::new();
        let mut rest = bytes;
        while !rest.is_empty() {
            let Some(end) = rest.iter().position(|byte| *byte == 0) else {
                if !longer {
                    words.push(String::from_utf8_lossy(rest).into_owned());
                }
                break;
            };
            words.push(String::from_utf8_lossy(&rest[..end]).into_owned());
            rest = &rest[end + 1..];
        }
        Self::new(words).cut(longer)
    }
}

impl fmt::Debug for RawArguments {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RawArguments({} words, not shown)", self.words.len())
    }
}

/// What a running command changes that must not be cut off half way.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Write {
    /// `terraform apply`: only an interrupt lets it end in order.
    Terraform(String),
    /// `helm upgrade`, `pulumi up`: stopped, the release hangs.
    Release(String),
}

/// A command line with its secrets hidden.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Command {
    text: String,
    label: Option<String>,
    is_cut: bool,
    is_title: bool,
    agent: Option<Agent>,
    resumes: Option<String>,
    write: Option<Write>,
    forwards: Forwards,
}

/// What stands where a command line went on.
const CUT: &str = "…cut";

impl Command {
    /// `program` is the name of the file it runs, which it can't choose as it
    /// chooses its first word.
    pub fn masked(raw: RawArguments, program: Option<&str>, masker: &dyn Masker) -> Self {
        // Off the words as they are: masked, a long relative path may be
        // taken for a key, and the id after a flag for its password.
        let agent = Agent::of_arguments(&raw.words);
        let resumes = agent.and_then(|agent| agent.resumed(&raw.words));
        let write = program.and_then(|program| Write::of(program, raw.words.get(1..)?));
        let words = masker.words(&raw.words);
        let mut text = masker.text(&words.join(" "));
        if raw.cut {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(CUT);
        }
        Self {
            text,
            label: label(&words, masker),
            is_cut: raw.cut,
            is_title: raw.title,
            agent,
            resumes,
            write,
            forwards: Forwards::of(&words),
        }
    }

    /// All of it, on as many lines as it has.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// A short name for what an interpreter or a package runner runs:
    /// `node …/vite/bin/vite.js` is `vite`. `None` where the program's own
    /// name says it.
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// It was longer than [`LONGEST`].
    pub fn is_cut(&self) -> bool {
        self.is_cut
    }

    /// The program wrote a title over it: its arguments are gone.
    pub fn is_title(&self) -> bool {
        self.is_title
    }

    pub fn agent(&self) -> Option<Agent> {
        self.agent
    }

    /// The conversation that this agent picked up again.
    pub fn resumes(&self) -> Option<&str> {
        self.resumes.as_deref()
    }

    pub fn write(&self) -> Option<&Write> {
        self.write.as_ref()
    }

    /// What a forward that it makes on `port` leads to.
    pub fn reached(&self, port: u16) -> Option<&str> {
        self.forwards.reached(port)
    }

    /// Where it makes `port` of this computer reachable.
    pub fn published(&self, port: u16) -> Option<&str> {
        self.forwards.published(port)
    }
}

// What a command does.

/// Terraform and those that are it by another name.
pub const TERRAFORM: [&str; 3] = ["terraform", "tofu", "terragrunt"];

fn program_name(program: &str) -> &str {
    program.strip_suffix(".exe").unwrap_or(program)
}

/// `program` is terraform: until its command line says what it does, it
/// counts as writing.
pub fn is_terraform(program: &str) -> bool {
    TERRAFORM.contains(&program_name(program))
}

impl Write {
    fn of(program: &str, arguments: &[String]) -> Option<Self> {
        let program = program_name(program);
        if is_terraform(program) {
            return terraform_write(program, arguments).map(Self::Terraform);
        }
        release_write(program, arguments).map(Self::Release)
    }
}

/// `state rm`, `run --all apply`.
fn terraform_operation(program: &str, arguments: &[String]) -> Option<String> {
    let mut words: Vec<&str> = Vec::new();
    let mut arguments = arguments.iter().map(String::as_str);
    while let Some(word) = arguments.next() {
        // These take a file, `=` or not.
        if matches!(word, "-var-file" | "--var-file" | "-backend-config" | "--backend-config") {
            arguments.next();
            continue;
        }
        words.push(word);
    }
    let all = words.iter().any(|word| matches!(*word, "--all" | "-a"));
    let mut plain = words.iter().filter(|word| !word.starts_with('-'));
    let first = *plain.next()?;
    let second = plain.next().map(|word| format!(" {word}")).unwrap_or_default();
    Some(match (program, first) {
        ("terragrunt", "run") if all => format!("run --all{second}"),
        ("terragrunt", "run" | "run-all") => format!("{first}{second}"),
        ("terraform" | "tofu", "state" | "workspace" | "providers") => format!("{first}{second}"),
        _ => first.to_owned(),
    })
}

/// What changes infrastructure, its state or the workspaces. `refresh` writes
/// the state unasked, and `test` makes and destroys real things.
fn terraform_write(program: &str, arguments: &[String]) -> Option<String> {
    let forced = arguments
        .iter()
        .filter_map(|word| word.strip_prefix("--").or(word.strip_prefix('-')))
        .any(|flag| match flag.split_once('=') {
            Some((name, value)) => name == "auto-approve" && value != "false",
            None => matches!(flag, "auto-approve" | "migrate-state" | "force-copy"),
        });
    let operation = terraform_operation(program, arguments);
    let writes = operation.as_deref().is_some_and(|operation| {
        let first = operation.split(' ').next().unwrap_or(operation);
        matches!(
            first,
            "apply"
                | "destroy"
                | "import"
                | "taint"
                | "untaint"
                | "force-unlock"
                | "apply-all"
                | "destroy-all"
                | "refresh"
                | "test"
        ) || matches!(
            operation,
            "state rm"
                | "state mv"
                | "state push"
                | "state replace-provider"
                | "workspace delete"
                | "run apply"
                | "run destroy"
        ) || ["run --all apply", "run --all destroy", "run-all apply", "run-all destroy"]
            .iter()
            .any(|start| operation.starts_with(start))
            || operation.ends_with(" refresh")
    });
    (forced || writes).then(|| match operation {
        Some(operation) => format!("{program} {operation}"),
        None => program.to_owned(),
    })
}

/// Its operation is the first word that is neither a flag nor what a flag
/// takes.
fn release_write(program: &str, arguments: &[String]) -> Option<String> {
    let (writes, taking): (&[&str], &[&str]) = match program {
        "helm" => (
            &["upgrade", "install", "rollback"],
            &[
                "--burst-limit",
                "--content-cache",
                "--kube-apiserver",
                "--kube-as-group",
                "--kube-as-user",
                "--kube-ca-file",
                "--kube-context",
                "--kube-tls-server-name",
                "--kube-token",
                "--kubeconfig",
                "-n",
                "--namespace",
                "--qps",
                "--registry-config",
                "--repository-cache",
                "--repository-config",
            ],
        ),
        "pulumi" => (
            &["up", "update", "destroy", "down"],
            &[
                "-C",
                "--color",
                "--cwd",
                "--memprofilerate",
                "--otel-traces",
                "--profiling",
                "--tracing",
                "--tracing-header",
                "-v",
                "--verbose",
            ],
        ),
        _ => return None,
    };
    let mut arguments = arguments.iter().map(String::as_str);
    while let Some(word) = arguments.next() {
        if word == "--" {
            return None;
        }
        if !word.starts_with('-') {
            return writes.contains(&word).then(|| format!("{program} {word}"));
        }
        if taking.contains(&word) {
            arguments.next();
        }
    }
    None
}

// Labels.

const LONGEST_LABEL: usize = 80;

/// Of the masked words: hidden first and cut after, since a URL cut in two
/// lost the `@` that says a password ends there.
fn label(words: &[String], masker: &dyn Masker) -> Option<String> {
    let (first, rest) = words.split_first()?;
    let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
    let program = program_name(file_name(first));
    let label = if let Some(runner) = runner(program) {
        run_by(runner, &rest)
    } else {
        let interpreter = interpreter(program)?;
        interpreted(interpreter, if program == "Python" { "python" } else { program }, &rest)?
    };
    Some(masker.text(&label).chars().take(LONGEST_LABEL).collect())
}

/// Programs that run a script, which says more than they do; `python3.12` is
/// `python`.
pub fn interpreter(program: &str) -> Option<&'static str> {
    let lower = program.to_lowercase();
    let end = lower.find(|c: char| c.is_numeric() || c == '.').unwrap_or(lower.len());
    ["node", "nodejs", "bun", "deno", "python", "pypy", "ruby", "perl", "php", "java"]
        .into_iter()
        .find(|name| *name == &lower[..end])
}

/// Programs that run a package's, themselves or as the script of `node`.
fn runner(program: &str) -> Option<&'static str> {
    Some(match program {
        "npm" | "npm-cli.js" => "npm",
        "npx" | "npx-cli.js" => "npx",
        "pnpm" | "pnpm.cjs" | "pnpm.js" => "pnpm",
        "pnpx" => "pnpx",
        "yarn" | "yarn.js" | "yarn.cjs" | "yarnpkg" => "yarn",
        "bunx" => "bunx",
        "uvx" => "uvx",
        "pipx" => "pipx",
        _ => return None,
    })
}

/// The flags after which a word is theirs, not a script.
fn takes_a_word(interpreter: &str, flag: &str) -> bool {
    let flags: &[&str] = match interpreter {
        "node" | "nodejs" => &[
            "-r",
            "--require",
            "--import",
            "--loader",
            "--experimental-loader",
            "--inspect-port",
            "--env-file",
            "--title",
            "--conditions",
            "-C",
        ],
        "python" | "pypy" => &["-X", "-W", "-Q"],
        "ruby" => &["-I", "-r", "-C", "-E"],
        "perl" => &["-I", "-M", "-m"],
        "java" => &["-cp", "-classpath", "--class-path", "-p", "--module-path", "--add-modules"],
        _ => &[],
    };
    flags.contains(&flag)
}

fn interpreted(interpreter: &str, program: &str, arguments: &[&str]) -> Option<String> {
    let mut rest = arguments;
    if let ("deno" | "bun", Some(first)) = (interpreter, arguments.first()) {
        match *first {
            "x" | "task" => return Some(format!("{program} {first} {}", arguments.get(1)?)),
            "run" | "exec" => rest = &arguments[1..],
            _ => {}
        }
    }
    while let Some((word, after)) = rest.split_first() {
        match (*word, interpreter) {
            ("-m", "python" | "pypy") => {
                return Some(format!("{program} -m {}", after.first()?));
            }
            ("-jar", "java") => return Some(file_name(after.first()?).to_owned()),
            // The program is in the command line: there is no script.
            ("-r", "php") => return Some(format!("{program} -r")),
            ("-e" | "--eval" | "-c" | "-p" | "--print", other) if other != "java" => {
                return Some(format!("{program} {word}"));
            }
            ("--", _) => {
                rest = after;
                break;
            }
            (flag, _) if flag.starts_with('-') => {
                let skipped = usize::from(takes_a_word(interpreter, flag));
                rest = after.get(skipped..).unwrap_or(&[]);
            }
            _ => break,
        }
    }
    let (script, after) = rest.split_first()?;
    let name = file_name(script);
    if interpreter == "java" {
        return Some(name.to_owned());
    }
    Some(runner(name).map_or_else(|| script_label(script), |runner| run_by(runner, after)))
}

/// `…/vite/bin/vite.js` is `vite`, `node_modules/@playwright/mcp/cli.js` is
/// `@playwright/mcp`, `.venv/bin/uvicorn` is `uvicorn`, others their file.
fn script_label(path: &str) -> String {
    // Folders whose `bin` has programs of many packages.
    const SHARED: [&str; 9] =
        ["usr", "local", "opt", "homebrew", "venv", "env", "sbin", "libexec", "Cellar"];
    let path = if cfg!(windows) { path.replace('\\', "/") } else { path.to_owned() };
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let part = |from_end: usize| parts.len().checked_sub(from_end).map(|at| parts[at]);
    let Some(file) = part(1) else { return path };
    match part(2) {
        Some(".bin") => return file.to_owned(),
        Some("bin") => {
            let package = part(3).filter(|name| !name.starts_with('.') && !SHARED.contains(name));
            let Some(package) = package else {
                return file.rsplit_once('.').map_or(file, |(name, _)| name).to_owned();
            };
            return match part(4) {
                Some(scope) if scope.starts_with('@') => format!("{scope}/{package}"),
                _ => package.to_owned(),
            };
        }
        _ => {}
    }
    if let Some(modules) = parts.iter().rposition(|part| *part == "node_modules") {
        match &parts[modules + 1..] {
            [scope, package, _, ..] if scope.starts_with('@') => {
                return format!("{scope}/{package}");
            }
            [package, _, ..] => return (*package).to_owned(),
            _ => {}
        }
    }
    file.to_owned()
}

/// `npm run dev`, `npx vite`, `pipx run black`.
fn run_by(runner: &str, arguments: &[&str]) -> String {
    let words: Vec<&str> =
        arguments.iter().copied().filter(|word| !word.starts_with('-')).collect();
    match (runner, words.as_slice()) {
        (_, []) => runner.to_owned(),
        ("pipx", ["run", tool, ..]) => format!("pipx run {tool}"),
        ("npx" | "pnpx" | "bunx" | "uvx" | "pipx", [first, ..]) => format!("{runner} {first}"),
        (_, [first, rest @ ..]) => {
            let named = match *first {
                "x" => "exec",
                "run-script" | "rr" => "run",
                other => other,
            };
            match (named, rest) {
                ("exec" | "dlx" | "run", [what, ..]) => format!("{runner} {named} {what}"),
                _ => format!("{runner} {first}"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::Bullets;

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    fn command(program: &str, line: &str) -> Command {
        Command::masked(RawArguments::new(words(line)), Some(program), &Bullets)
    }

    #[test]
    fn what_a_command_holds_is_masked_and_nothing_prints_it_raw() {
        let raw = RawArguments::new(words("mysql --password hunter2 shop"));
        assert_eq!(format!("{raw:?}"), "RawArguments(4 words, not shown)");
        let command = Command::masked(raw, None, &Bullets);
        assert_eq!(command.text(), "mysql --password •••••• shop");
        assert!(!format!("{command:?}").contains("hunter2"));
    }

    #[test]
    fn a_long_command_line_loses_its_last_word_whole() {
        let raw = RawArguments::split(b"a\0--token\0hunt", true);
        assert_eq!(Command::masked(raw, None, &Bullets).text(), "a --token …cut");
        let raw = RawArguments::split(b"a\0b\0", false);
        assert_eq!(Command::masked(raw, None, &Bullets).text(), "a b");
        let raw = RawArguments::split(b"a title", false).title(true);
        assert_eq!(Command::masked(raw, None, &Bullets).text(), "a title");
        assert_eq!(Command::masked(RawArguments::split(b"", true), None, &Bullets).text(), "…cut");
    }

    #[test]
    fn writes_are_known_by_their_words() {
        for (line, write) in [
            ("terraform apply", Some("terraform apply")),
            ("terraform -chdir=infra apply plan.out", Some("terraform apply")),
            ("terraform plan -var-file apply", None),
            ("terraform -var-file apply.tfvars plan", None),
            ("terraform state rm aws_vpc.main", Some("terraform state rm")),
            ("terraform state list", None),
            ("terraform workspace delete old", Some("terraform workspace delete")),
            ("tofu init -migrate-state", Some("tofu init")),
            ("tofu plan", None),
            ("terraform apply -auto-approve", Some("terraform apply")),
            ("terraform refresh", Some("terraform refresh")),
            ("terragrunt run --all apply", Some("terragrunt run --all apply")),
            ("terragrunt run --all plan", None),
            ("terragrunt run-all destroy", Some("terragrunt run-all destroy")),
            ("terragrunt run apply", Some("terragrunt run apply")),
            ("terraform", None),
        ] {
            let tool = line.split(' ').next().unwrap();
            let expected = write.map(|write| Write::Terraform(write.to_owned()));
            assert_eq!(command(tool, line).write().cloned(), expected, "{line}");
        }
        for (line, write) in [
            ("helm --kube-context acme-prod -n acme upgrade shop .", Some("helm upgrade")),
            ("helm template shop . --set mode=upgrade", None),
            ("helm list", None),
            ("helm -- upgrade", None),
            ("pulumi -C infra up", Some("pulumi up")),
            ("pulumi preview", None),
        ] {
            let tool = line.split(' ').next().unwrap();
            let expected = write.map(|write| Write::Release(write.to_owned()));
            assert_eq!(command(tool, line).write().cloned(), expected, "{line}");
        }
        assert_eq!(command("node", "terraform apply").write(), None, "its file decides");
    }

    #[test]
    fn a_label_says_what_an_interpreter_runs() {
        for (line, label) in [
            ("node /work/globex/node_modules/vite/bin/vite.js --port 5173", Some("vite")),
            ("node /work/globex/node_modules/.bin/eslint src", Some("eslint")),
            ("node /work/globex/node_modules/@playwright/mcp/cli.js", Some("@playwright/mcp")),
            ("node --inspect --require ts-node/register server.ts", Some("server.ts")),
            (
                "/opt/homebrew/bin/node /opt/homebrew/lib/node_modules/npm/bin/npm-cli.js exec @playwright/mcp",
                Some("npm exec @playwright/mcp"),
            ),
            ("node /usr/local/bin/npm run dev", Some("npm run dev")),
            ("npm exec @playwright/mcp", Some("npm exec @playwright/mcp")),
            (
                "npx -y @modelcontextprotocol/server-filesystem /tmp",
                Some("npx @modelcontextprotocol/server-filesystem"),
            ),
            ("pnpm dev", Some("pnpm dev")),
            ("uvx mcp-server-fetch", Some("uvx mcp-server-fetch")),
            ("python -m http.server 8000", Some("python -m http.server")),
            ("python3.12 -u -m uvicorn app:main", Some("python3.12 -m uvicorn")),
            (
                "/Library/Frameworks/Python.app/Contents/MacOS/Python manage.py runserver",
                Some("manage.py"),
            ),
            ("python3 /work/globex/.venv/bin/uvicorn app:main", Some("uvicorn")),
            ("python3 -c import time", Some("python3 -c")),
            ("ruby bin/rails server", Some("rails")),
            ("java -Xmx2g -jar /opt/acme/globex-server.jar", Some("globex-server.jar")),
            ("deno run --allow-net main.ts", Some("main.ts")),
            ("bun run dev.ts", Some("dev.ts")),
            ("next-server", None),
            ("zsh -l", None),
            ("pythonista x", None),
        ] {
            assert_eq!(command("", line).label(), label, "{line}");
        }
        assert_eq!(Command::masked(RawArguments::new(vec![]), None, &Bullets).label(), None);
    }

    #[test]
    fn words_end_at_their_nuls_and_one_that_is_cut_is_none() {
        let split = |bytes: &[u8], longer| {
            let raw = RawArguments::split(bytes, longer);
            (raw.words.to_vec(), raw.cut)
        };
        let words = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect();
        assert_eq!(split(b"a\0\0b c\0", false), (words(&["a", "", "b c"]), false));
        assert_eq!(split(b"a\0--password=hal", true), (words(&["a"]), true));
        assert_eq!(split(b"a\0unended", false), (words(&["a", "unended"]), false));
        assert_eq!(split(b"", false), (vec![], false));
    }

    #[test]
    fn a_label_is_masked_and_then_cut() {
        let line = format!("npx git+https://acme:{}@git.test/{}", "x".repeat(100), "t".repeat(90));
        let command = command("", &line);
        let label = command.label().unwrap();
        assert_eq!(label.chars().count(), LONGEST_LABEL);
        assert!(label.starts_with("npx git+https://acme:••••••@git.test/ttt"), "{label}");
    }
}
