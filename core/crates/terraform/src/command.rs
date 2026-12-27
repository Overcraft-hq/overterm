//! What a command would have Terraform do: `terraform`, `tofu` and `terragrunt` as
//! a pane's line or a process's arguments have them, and what only probably runs one
//! of them (`make apply`). Never run.
//!
//! What a command names is kept only where it names a place: a folder, a workspace,
//! a file. The value of a `-var` and a `-backend-config=password=…` are left where
//! they stand. What the shell works out first (`$ENV`) is nobody's name, and
//! [`Command::is_unsettled`] says that there was something of the kind.

use overterm_command_line as shell;

/// The programs that are Terraform, or run it on what they are told to.
pub const TOOLS: [&str; 3] = ["terraform", "tofu", "terragrunt"];

/// What runs it more often than not, where a checkout's roots are its business.
const PROBABLE: [&str; 5] = ["atlantis", "just", "make", "task", "tf"];

/// What Terraform and OpenTofu take for a command. `env` is what `workspace` was
/// called, and is still taken.
const COMMANDS: [&str; 30] = [
    "apply",
    "console",
    "destroy",
    "env",
    "fmt",
    "force-unlock",
    "get",
    "graph",
    "import",
    "init",
    "login",
    "logout",
    "metadata",
    "modules",
    "output",
    "plan",
    "providers",
    "push",
    "query",
    "refresh",
    "show",
    "stacks",
    "state",
    "taint",
    "test",
    "untaint",
    "validate",
    "version",
    "workspace",
    "backend",
];

/// Terragrunt's own, which the command to run may stand behind.
const OVER: [&str; 5] = ["exec", "graph", "run", "run-all", "stack"];

/// And the rest of its own, which Terraform hasn't got.
const TERRAGRUNTS: [&str; 15] = [
    "catalog",
    "dag",
    "find",
    "graph-dependencies",
    "hcl",
    "hclfmt",
    "hclvalidate",
    "info",
    "list",
    "output-module-groups",
    "render",
    "render-json",
    "scaffold",
    "terragrunt-info",
    "validate-inputs",
];

/// The word after these is what they do.
const GROUPS: [&str; 5] = ["backend", "metadata", "providers", "state", "workspace"];

/// Terragrunt's flags that have the next word: it is no command. One that is missing
/// here costs nothing unless its value is called like a command.
const VALUED: [&str; 16] = [
    "config",
    "download-dir",
    "feature",
    "filter",
    "iam-assume-role",
    "json-out-dir",
    "log-format",
    "log-level",
    "out-dir",
    "parallelism",
    "queue-exclude-dir",
    "queue-include-dir",
    "queue-include-units-reading",
    "source",
    "tf-path",
    "working-dir",
];

/// The same of `make`, `just` and `task`, whose other words are targets.
const RUNNERS_VALUED: [&str; 16] = [
    "-C",
    "-I",
    "-W",
    "-d",
    "-f",
    "-l",
    "-o",
    "-t",
    "--concurrency",
    "--dir",
    "--directory",
    "--file",
    "--justfile",
    "--output",
    "--taskfile",
    "--working-directory",
];

/// A name or a path that is longer is none.
const LONGEST: usize = 1024;

/// How many `terragrunt exec --` one in another are read.
const DEEPEST: usize = 4;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Command {
    /// The program, without its folder: `terraform`, `make`.
    pub tool: String,
    /// `apply`, `state rm`, `workspace select`; Terragrunt's `run` and `run --all` are
    /// taken off. `None` where none is given, and where the shell works it out.
    pub operation: Option<String>,
    /// In every unit under its folder, or on all that a unit bears on: Terragrunt's
    /// `run --all`, `run-all`, `apply-all`, `stack run`, `graph`.
    pub is_everywhere: bool,
    /// Where it runs, from where the command does: `-chdir=`, `--working-dir`.
    pub folder: Option<String>,
    pub workspace: Option<String>,
    /// What stands in for `.terraform`.
    pub data_dir: Option<String>,
    pub var_files: Vec<String>,
    /// The files among its `-backend-config`s, never a setting.
    pub backend_files: Vec<String>,
    /// `-auto-approve`: nobody is asked.
    pub approves_itself: bool,
    /// `init -migrate-state` or `-force-copy`: a state goes to another backend.
    pub moves_state: bool,
    /// OpenTofu's `-show-sensitive`.
    pub shows_sensitive: bool,
    /// It is not Terraform's own command that says so.
    pub is_probable: bool,
    /// The shell works out some of it first. What that was isn't here.
    pub is_unsettled: bool,
}

/// Every command of `line` that is Terraform's, in order.
pub fn commands(line: &str) -> Vec<Command> {
    split(line).iter().filter_map(|command| of(command, DEEPEST)).collect()
}

/// The first of them, or else what probably runs one.
pub fn command(line: &str) -> Option<Command> {
    let all = split(line);
    let sure = all.iter().find_map(|command| of(command, DEEPEST));
    sure.or_else(|| all.iter().find_map(probable))
}

/// The line's commands, without where the shell sends what they say.
fn split(line: &str) -> Vec<shell::Command> {
    let mut all = shell::commands(line);
    for command in &mut all {
        let mut words = std::mem::take(&mut command.arguments).into_iter();
        while let Some(mut word) = words.next() {
            let Some(at) = word.find(['<', '>']) else {
                command.arguments.push(word);
                continue;
            };
            // `> log`: the file is the next word. `<(sops -d acme.enc)` has none and
            // stays, for whoever takes it to know that it is no file's name.
            let is_apart = word[at..].bytes().all(|byte| matches!(byte, b'<' | b'>'));
            if is_apart && words.next().is_none() && &word[at..] == "<" {
                command.arguments.push(word);
                continue;
            }
            word.truncate(at);
            // `2>log`: the number is of what is sent.
            if !word.bytes().all(|byte| byte.is_ascii_digit()) {
                command.arguments.push(word);
            }
        }
    }
    all
}

/// The shells that a script is written for.
const SHELLS: [&str; 5] = ["bash", "dash", "ksh", "sh", "zsh"];

/// Whether a program of this name may be one of Terraform's, which its arguments then
/// tell ([`of_process`]): a version manager's stand-in is a script, and runs as its shell.
pub fn may_be(program: &str) -> bool {
    file_name(program).is_some_and(|name| TOOLS.contains(&&*name) || SHELLS.contains(&&*name))
}

/// As a process's first word names its program: with its folder or without, Windows' way
/// too, and where a disk makes no difference of them in capitals.
fn file_name(program: &str) -> Option<String> {
    let name = program.rsplit(['/', '\\']).next()?;
    Some(shell::command(&[name.to_owned()])?.tool.to_lowercase())
}

/// What a process was started with, its own name first: `terraform apply`, or a shell
/// that runs a script of the name (`bash /…/terraform plan`).
pub fn of_process(arguments: &[String]) -> Option<Command> {
    let (first, mut rest) = arguments.split_first()?;
    let mut name = file_name(first)?;
    if SHELLS.contains(&&*name) {
        /// Their options that have the next word.
        const VALUED: [&str; 6] = ["+O", "+o", "-O", "-o", "--init-file", "--rcfile"];
        let mut script;
        loop {
            (script, rest) = rest.split_first()?;
            if VALUED.contains(&&**script) {
                rest = rest.get(1..)?;
            } else if !script.starts_with(['-', '+']) {
                break;
            }
        }
        name = file_name(script)?;
    }
    TOOLS.contains(&&*name).then(|| Command::read(&name, rest))
}

fn of(command: &shell::Command, left: usize) -> Option<Command> {
    if !TOOLS.contains(&&*command.tool) {
        return None;
    }
    if let Some(inner) = executed(command) {
        let mut inner = of(&shell::command(inner)?, left.checked_sub(1)?)?;
        let outer = Command::read(&command.tool, &command.arguments);
        inner.folder = inner.folder.or(outer.folder);
        inner.is_unsettled |= outer.is_unsettled;
        return Some(inner.with_assigned(command));
    }
    Some(Command::read(&command.tool, &command.arguments).with_assigned(command))
}

/// The words that `terragrunt exec -- …` runs.
fn executed(command: &shell::Command) -> Option<&[String]> {
    let all = &command.arguments;
    let dashes = all.iter().position(|word| word == "--")?;
    let is_exec = command.tool == "terragrunt"
        && words(&all[..dashes], &VALUED, true).first().is_some_and(|word| *word == "exec");
    is_exec.then(|| &all[dashes + 1..])
}

fn probable(command: &shell::Command) -> Option<Command> {
    let tool = &*command.tool;
    let is_script = || {
        let ends = [".sh", ".ps1", ".cmd", ".bat"];
        tool.starts_with("deploy") && ends.iter().any(|end| tool.ends_with(end))
    };
    let mut found = if tool == "tf" {
        Command::read(tool, &command.arguments)
    } else if PROBABLE.contains(&tool) {
        let mut found = Command { tool: tool.to_owned(), ..Command::default() };
        // `ENV=acme` is a setting and may be a secret, `4` is how many at once.
        let is_target =
            |word: &&&str| !word.contains('=') && !word.bytes().all(|byte| byte.is_ascii_digit());
        let words = words(&command.arguments, &RUNNERS_VALUED, false);
        let target = words.iter().find(is_target);
        found.operation = target.and_then(|word| found.settled(word));
        found
    } else if is_script() {
        // What a script is given may be anything.
        let first = command.arguments.iter().find(|word| COMMANDS.contains(&&***word));
        Command { tool: tool.to_owned(), operation: first.cloned(), ..Command::default() }
    } else {
        return None;
    };
    found.is_probable = true;
    Some(found.with_assigned(command))
}

/// The words of `arguments` that are no flag and no flag's value. `valued` has names
/// without their dashes where `is_named`.
fn words<'a>(arguments: &'a [String], valued: &[&str], is_named: bool) -> Vec<&'a str> {
    let mut words = Vec::new();
    let mut all = arguments.iter().map(String::as_str);
    while let Some(word) = all.next() {
        if !word.starts_with('-') {
            words.push(word);
            continue;
        }
        let name = if is_named { plain_name(word) } else { word };
        if valued.contains(&name) {
            all.next();
        } else if word == "--set" && !is_named {
            // `just --set token …`.
            all.nth(1);
        }
    }
    words
}

/// `working-dir` of `--working-dir` and of the older `--terragrunt-working-dir`.
fn plain_name(flag: &str) -> &str {
    let name = flag.trim_start_matches('-');
    name.strip_prefix("terragrunt-").unwrap_or(name)
}

/// Whether the shell puts something else there: a variable, what a command says.
fn is_worked_out(text: &str) -> bool {
    text.contains(['$', '`', '<', '>'])
}

impl Command {
    fn read(tool: &str, arguments: &[String]) -> Self {
        let mut command = Self { tool: tool.to_owned(), ..Self::default() };
        command.flags(arguments);
        let is_grunt = tool == "terragrunt";
        let words = words(arguments, if is_grunt { &VALUED } else { &[] }, true);
        command.operation = match is_grunt {
            true => command.behind(&words),
            false => command.operation(&words),
        };
        command
    }

    /// Terraform's own command: the first word, and the second in a group.
    fn operation(&mut self, words: &[&str]) -> Option<String> {
        let first = match self.settled(words.first()?)? {
            env if env == "env" => "workspace".to_owned(),
            first => first,
        };
        match words.get(1) {
            Some(second) if GROUPS.contains(&&*first) => {
                Some(format!("{first} {}", self.settled(second)?))
            }
            _ => Some(first),
        }
    }

    /// The same behind Terragrunt's own.
    fn behind(&mut self, words: &[&str]) -> Option<String> {
        // A flag nobody listed may have left its value here, `$ENV` too.
        let known = |word: &&str| {
            let one = word.strip_suffix("-all").unwrap_or(word);
            COMMANDS.contains(&one) || OVER.contains(&one) || TERRAGRUNTS.contains(word)
        };
        let start = |words: &[&str]| {
            let worked_out = || words.iter().position(|word| is_worked_out(word));
            words.iter().position(known).or_else(worked_out).unwrap_or(0)
        };
        let mut words = words;
        for _ in 0..DEEPEST {
            words = &words[start(words)..];
            let Some(first) = words.first() else { break };
            let is_graph = *first == "graph" && words[1..].iter().any(known);
            if *first == "run" || *first == "run-all" || *first == "stack" || is_graph {
                self.is_everywhere |= *first != "run";
                words = &words[1..];
            } else if let Some(one) = first.strip_suffix("-all") {
                self.is_everywhere = true;
                return Some(one.to_owned());
            } else {
                break;
            }
        }
        self.operation(words)
    }

    fn flags(&mut self, arguments: &[String]) {
        let is_grunt = self.tool == "terragrunt";
        let mut all = arguments.iter().map(String::as_str);
        while let Some(word) = all.next() {
            let Some(flag) = word.strip_prefix('-') else { continue };
            let flag = flag.strip_prefix('-').unwrap_or(flag);
            let (name, value) = match flag.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (flag, None),
            };
            // As Go reads one: whatever isn't a no is a yes, or no command at all.
            let is_on = !matches!(value, Some("0" | "f" | "F" | "false" | "False" | "FALSE"));
            match name {
                // Only with its `=`, or Terraform refuses.
                "chdir" => self.folder = value.and_then(|value| self.settled(value)),
                "auto-approve" => self.approves_itself |= is_on,
                "migrate-state" | "force-copy" => self.moves_state |= is_on,
                "show-sensitive" => self.shows_sensitive |= is_on,
                "var" if value.is_none() => drop(all.next()),
                "var-file" => {
                    let file = value.or_else(|| all.next());
                    let file = file.and_then(|file| self.settled(file));
                    self.var_files.extend(file);
                }
                "backend-config" => {
                    let file = value.or_else(|| all.next());
                    // A setting, and it may be a password.
                    let file = file.filter(|file| !file.contains('='));
                    let file = file.and_then(|file| self.settled(file));
                    self.backend_files.extend(file);
                }
                "all" | "a" | "graph" if is_grunt => self.is_everywhere |= is_on,
                _ if is_grunt && plain_name(name) == "working-dir" => {
                    let folder = value.or_else(|| all.next());
                    self.folder = folder.and_then(|folder| self.settled(folder));
                }
                _ => {}
            }
        }
    }

    /// What is assigned before it: where it runs, and more flags.
    fn with_assigned(mut self, command: &shell::Command) -> Self {
        let mut name = |name: &str| self.settled(command.assigned(name)?);
        let workspace = name("TF_WORKSPACE");
        let data_dir = name("TF_DATA_DIR");
        let folder = name("TG_WORKING_DIR").or_else(|| name("TERRAGRUNT_WORKING_DIR"));
        self.workspace = self.workspace.or(workspace);
        self.data_dir = self.data_dir.or(data_dir);
        if self.tool == "terragrunt" {
            self.folder = self.folder.or(folder);
        }
        let operation = self.operation.as_deref().unwrap_or_default();
        let own = format!("TF_CLI_ARGS_{}", operation.replace(['-', ' '], "_"));
        for name in ["TF_CLI_ARGS", &own] {
            if let Some(more) = command.assigned(name) {
                self.is_unsettled |= is_worked_out(more);
                self.flags(&shell::words(more));
            }
        }
        self
    }

    /// `text` as a name or a path, where it is one.
    fn settled(&mut self, text: &str) -> Option<String> {
        if text.is_empty() {
            return None;
        }
        if is_worked_out(text) || text.len() > LONGEST || text.chars().any(char::is_control) {
            self.is_unsettled = true;
            return None;
        }
        Some(text.to_owned())
    }

    /// Whether it changes what is there or a state, or takes a workspace away; and
    /// where nobody can say what it does before the shell has.
    pub fn is_write(&self) -> bool {
        /// `refresh` writes a state and asks nobody, `test` makes real things where
        /// its providers aren't mocked.
        const WRITES: [&str; 16] = [
            "apply",
            "backend bootstrap",
            "backend delete",
            "backend migrate",
            "destroy",
            "force-unlock",
            "import",
            "refresh",
            "state mv",
            "state push",
            "state replace-provider",
            "state rm",
            "taint",
            "test",
            "untaint",
            "workspace delete",
        ];
        let is_one = match &self.operation {
            Some(operation) => WRITES.contains(&&**operation),
            None => self.is_unsettled && !self.is_probable,
        };
        is_one || self.approves_itself || self.moves_state
    }

    /// Whether it may hold a state's lock while it runs: every command but those that are
    /// known to take none, and also one that nobody can tell.
    pub fn may_lock(&self) -> bool {
        const LOCKLESS: [&str; 23] = [
            "fmt",
            "get",
            "graph",
            "login",
            "logout",
            "metadata",
            "metadata functions",
            "modules",
            "output",
            "providers",
            "providers lock",
            "providers mirror",
            "providers schema",
            "show",
            "state list",
            "state pull",
            "state show",
            "validate",
            "version",
            "workspace",
            "workspace list",
            "workspace select",
            "workspace show",
        ];
        match &self.operation {
            Some(operation) => !LOCKLESS.contains(&&**operation),
            // Alone it says how it is used.
            None => self.is_unsettled || self.is_probable || self.is_everywhere,
        }
    }

    /// Whether it prints what is marked sensitive, or an output's value, as it is:
    /// what a pane that ran it shows is kept nowhere.
    pub fn prints_secrets(&self) -> bool {
        const PRINTS: [&str; 5] = ["console", "output", "show", "state pull", "state show"];
        let is_one = self.operation.as_deref().is_some_and(|it| PRINTS.contains(&it));
        is_one || self.shows_sensitive
    }

    /// The files it names, which say what it is for.
    pub fn files(&self) -> impl Iterator<Item = &str> {
        self.var_files.iter().chain(&self.backend_files).map(String::as_str)
    }

    /// `terraform state rm`, `terragrunt run --all apply`.
    pub fn said(&self) -> String {
        let mut said = self.tool.clone();
        if self.is_everywhere {
            said.push_str(" run --all");
        }
        if let Some(operation) = &self.operation {
            said.push(' ');
            said.push_str(operation);
        }
        said
    }
}
