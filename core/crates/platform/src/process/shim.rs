//! The `.cmd` files that npm, pnpm and yarn put into a folder of programs on
//! Windows. All each does is start something, mostly node with a script, so it
//! is read here and that is started: without `cmd.exe`, which takes a line
//! apart by rules of its own, looks for `node` in the folder it stands in
//! first, and asks whether to end the batch job after a Ctrl-C.

use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use super::command::{Environment, find_program, in_folder};

/// They have some 20 lines.
const MOST: u64 = 64 << 10;

const NODE_PATH: &str = "NODE_PATH";

/// What such a file starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shim {
    folder: PathBuf,
    program: Program,
    arguments: Vec<OsString>,
    node_path: NodePath,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Program {
    /// One beside the file, else the one in `PATH`.
    Named(String),
    /// It may be another such file.
    File(PathBuf),
}

/// Where else node looks for packages, which pnpm says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct NodePath {
    /// When the person has none.
    alone: Option<String>,
    /// What goes before and after theirs.
    around: Option<(String, String)>,
}

impl Shim {
    /// None for a file that does anything else, however little: that is for
    /// `cmd.exe` to run.
    pub fn read(file: &Path) -> Option<Self> {
        let mut text = String::new();
        File::open(file).ok()?.take(MOST).read_to_string(&mut text).ok()?;
        Self::parse(&text, file.parent()?)
    }

    /// What it starts, if it says that by name: mostly `node`.
    pub fn name(&self) -> Option<&str> {
        match &self.program {
            Program::Named(name) => Some(name),
            Program::File(_) => None,
        }
    }

    /// The program it starts in this environment.
    pub fn program(&self, environment: &Environment) -> Option<PathBuf> {
        match &self.program {
            Program::Named(name) => {
                in_folder(&self.folder, name).or_else(|| find_program(name, environment))
            }
            Program::File(path) => Some(path.clone()),
        }
    }

    /// What that is told before the arguments of whoever starts it: its script.
    pub fn arguments(&self) -> &[OsString] {
        &self.arguments
    }

    /// The environment it gives that.
    #[must_use]
    pub fn environment(&self, environment: Environment) -> Environment {
        let theirs = environment.get(NODE_PATH).filter(|theirs| !theirs.is_empty());
        let path = match (theirs, &self.node_path) {
            (Some(theirs), NodePath { around: Some((before, after)), .. }) => {
                let mut path = OsString::from(before);
                path.push(theirs);
                path.push(after);
                path
            }
            (None, NodePath { alone: Some(alone), .. }) => alone.into(),
            _ => return environment,
        };
        environment.with(NODE_PATH, path)
    }

    fn parse(text: &str, folder: &Path) -> Option<Self> {
        // The same line twice where node may be beside it: the second is for
        // the one in `PATH`.
        let mut starts: Vec<Vec<Token>> = Vec::new();
        let mut name = None;
        let mut node_path = NodePath::default();
        for line in text.lines() {
            let line = line.trim().trim_start_matches('@').trim();
            let known = line.to_ascii_lowercase();
            if let Some(start) = known.strip_suffix("%*") {
                let start = start.strip_prefix(LEAVES).unwrap_or(start);
                let end = known.len() - "%*".len();
                starts.push(tokens(&line[end - start.len()..end])?);
            } else if let Some(value) = known.strip_prefix("set ").map(|_| line[4..].trim()) {
                let value = value.strip_prefix('"').map_or(Some(value), |it| it.strip_suffix('"'));
                let (variable, value) = value?.split_once('=')?;
                match &*variable.to_ascii_lowercase() {
                    "_prog" if !value.contains('%') => name = Some(value.to_owned()),
                    "_prog" => {}
                    "node_path" => node_path.set(value)?,
                    "dp0" if value == "%~dp0" => {}
                    "pathext" if value.eq_ignore_ascii_case("%PATHEXT:;.JS;=;%") => {}
                    _ => return None,
                }
            } else if !KNOWN.contains(&&*known)
                && !(known.starts_with("if exist \"") && known.ends_with(".exe\" ("))
            {
                return None;
            }
        }
        let start = starts.pop()?;
        if starts.iter().any(|other| other[1..] != start[1..]) {
            return None;
        }
        let mut words = start.into_iter();
        let program = match words.next()? {
            Token::Text(text) if text == "%_prog%" => Program::of(name?)?,
            // Alone a name may be a word of `cmd`'s own.
            Token::Text(text) => match Program::of(text)? {
                Program::Named(_) if starts.is_empty() => return None,
                program => program,
            },
            Token::Below(names) => Program::File(below(folder, &names)),
        };
        let arguments = words.map(|word| match word {
            Token::Text(text) => (!text.contains('%')).then(|| text.into()),
            Token::Below(names) => Some(below(folder, &names).into_os_string()),
        });
        let arguments = arguments.collect::<Option<_>>()?;
        let shim = Self { folder: folder.to_owned(), program, arguments, node_path };
        // Any other file is opened by what Windows opens its kind with.
        match &shim.program {
            Program::File(path) if !may_start(path) => None,
            _ => Some(shim),
        }
    }
}

/// How npm's ends its own part before the line that starts the program.
const LEAVES: &str = "endlocal & goto #_undefined_# 2>nul || title %comspec% & ";

/// What else is in them, in small letters.
const KNOWN: &[&str] = &[
    "",
    "echo off",
    "goto start",
    ":find_dp0",
    "exit /b",
    "exit /b %errorlevel%",
    ":start",
    "setlocal",
    "endlocal",
    "call :find_dp0",
    "if not defined node_path (",
    ") else (",
    ")",
];

impl Program {
    fn of(text: String) -> Option<Self> {
        let is_whole = text.as_bytes().get(1..3) == Some(b":\\") || text.starts_with(r"\\");
        if text.contains('%') {
            None
        } else if is_whole {
            Some(Self::File(text.into()))
        } else {
            (!text.is_empty() && !text.contains(['\\', '/', ':'])).then_some(Self::Named(text))
        }
    }
}

fn may_start(path: &Path) -> bool {
    let is = |known: &&str| path.extension().is_some_and(|it| it.eq_ignore_ascii_case(known));
    ["exe", "bat", "cmd"].iter().any(is)
}

impl NodePath {
    fn set(&mut self, value: &str) -> Option<()> {
        let theirs = format!("%{NODE_PATH}%");
        if let Some((before, after)) = value.split_once(&theirs) {
            self.around = Some((before.to_owned(), after.to_owned()));
            return (!before.contains('%') && !after.contains('%')).then_some(());
        }
        self.alone = Some(value.to_owned());
        (!value.contains('%')).then_some(())
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Token {
    Text(String),
    /// The names of a path that begins at the file's folder.
    Below(String),
}

impl Token {
    fn of(text: String) -> Self {
        let names = ["%dp0%", "%~dp0"].iter().find_map(|folder| text.strip_prefix(folder));
        match names {
            Some(names) if !names.contains('%') => Self::Below(names.to_owned()),
            _ => Self::Text(text),
        }
    }
}

/// None if there is anything in it that `cmd.exe` would do something about.
fn tokens(line: &str) -> Option<Vec<Token>> {
    let mut tokens = Vec::new();
    let (mut token, mut is_quoted) = (None::<String>, false);
    for letter in line.chars() {
        match letter {
            '"' if token.as_ref().is_some_and(|token| token.ends_with('\\')) => return None,
            '"' => {
                is_quoted = !is_quoted;
                token.get_or_insert_default();
            }
            ' ' | '\t' if !is_quoted => tokens.extend(token.take().map(Token::of)),
            '&' | '|' | '<' | '>' | '^' | '(' | ')' if !is_quoted => return None,
            _ => token.get_or_insert_default().push(letter),
        }
    }
    tokens.extend(token.map(Token::of));
    (!is_quoted && !tokens.is_empty()).then_some(tokens)
}

fn below(folder: &Path, names: &str) -> PathBuf {
    let mut path = folder.to_owned();
    for name in names.split(['\\', '/']) {
        match name {
            "" | "." => {}
            ".." => {
                path.pop();
            }
            name => path.push(name),
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    const NPM: &str = r#"@ECHO off
GOTO start
:find_dp0
SET dp0=%~dp0
EXIT /b
:start
SETLOCAL
CALL :find_dp0

IF EXIST "%dp0%\node.exe" (
  SET "_prog=%dp0%\node.exe"
) ELSE (
  SET "_prog=node"
  SET PATHEXT=%PATHEXT:;.JS;=;%
)

endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & "%_prog%" --no-warnings --a=b "%dp0%\node_modules\@a b\tool\cli.js" %*
"#;

    const PNPM: &str = r#"@SETLOCAL
@IF NOT DEFINED NODE_PATH (
  @SET "NODE_PATH=C:\pnpm\5\node_modules"
) ELSE (
  @SET "NODE_PATH=C:\pnpm\5\node_modules;%NODE_PATH%"
)
@IF EXIST "%~dp0\node.exe" (
  "%~dp0\node.exe"  "%~dp0\global\5\x\cli.js" %*
) ELSE (
  @SETLOCAL
  @SET PATHEXT=%PATHEXT:;.JS;=;%
  node  "%~dp0\global\5\x\cli.js" %*
)
"#;

    fn folder() -> &'static Path {
        Path::new(if cfg!(windows) { r"C:\bin\npm" } else { "/bin/npm" })
    }

    fn parse(text: &str) -> Option<Shim> {
        let shim = Shim::parse(text, folder());
        assert_eq!(shim, Shim::parse(&text.replace('\n', "\r\n"), folder()));
        shim
    }

    fn node() -> Program {
        Program::Named("node".into())
    }

    #[test]
    fn npms_starts_node_with_its_script() {
        let shim = parse(NPM).unwrap();
        assert_eq!(shim.name(), Some("node"));
        let script = folder().join("node_modules").join("@a b").join("tool").join("cli.js");
        assert_eq!(shim.arguments, ["--no-warnings", "--a=b", script.to_str().unwrap()]);
        // As it was made for some years.
        let older = NPM.replace("endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & ", "")
            + "ENDLOCAL\nEXIT /b %errorlevel%\n";
        assert_eq!(parse(&older), Some(shim));
    }

    #[test]
    fn pnpms_says_where_else_packages_are() {
        let shim = parse(PNPM).unwrap();
        assert_eq!(shim.program, node());
        let script = folder().join("global").join("5").join("x").join("cli.js");
        assert_eq!(shim.arguments, [script]);
        let path = |given: Environment| {
            shim.environment(given).get(NODE_PATH).unwrap().to_str().unwrap().to_owned()
        };
        assert_eq!(path(Environment::empty()), r"C:\pnpm\5\node_modules");
        let theirs = Environment::empty().with(NODE_PATH, "D:\\own");
        assert_eq!(path(theirs), r"C:\pnpm\5\node_modules;D:\own");
        let none = parse(NPM).unwrap().environment(Environment::empty());
        assert_eq!(none, Environment::empty());
    }

    #[test]
    fn one_may_start_a_program_or_another_of_them() {
        let native = NPM.replace(r#""%_prog%" --no-warnings --a=b"#, "").replace("cli.js", "x.exe");
        let program = folder().join("node_modules").join("@a b").join("tool").join("x.exe");
        assert_eq!(parse(&native).unwrap().program, Program::File(program));
        assert_eq!(parse(&native).unwrap().arguments, [""; 0]);
        // yarn's.
        let next = parse("@\"%~dp0\\..\\Data\\global\\.bin\\tool.cmd\"   %*\n").unwrap();
        let there = folder().parent().unwrap().join("Data").join("global").join(".bin");
        assert_eq!((next.name(), &next.program), (None, &Program::File(there.join("tool.cmd"))));
        let whole = parse("@\"C:\\a b\\tool.exe\" one %*").unwrap();
        assert_eq!(whole.program, Program::File(r"C:\a b\tool.exe".into()));
        assert_eq!(whole.arguments, ["one"]);
    }

    #[test]
    fn whatever_does_more_is_not_one() {
        for more in [
            "SET OTHER=1",
            "SET \"_prog=/bin/sh\"",
            "SET NODE_PATH=%APPDATA%\\x",
            "IF DEFINED X (",
            "del x",
            "node other.js %*",
        ] {
            assert_eq!(parse(&format!("{NPM}{more}\n")), None, "{more}");
        }
        for other in [
            "",
            "@echo off\nmise x -- gopls %*",
            "@echo off\n",
            "\"%dp0%\\%NAME%\" %*",
            "\"%dp0%\\script.js\" %*",
            "node \"%dp0%\\a.js\" > \"%dp0%\\b\" %*",
            "node a.js & node b.js %*",
            "node \"a.js %*",
            "node \"%dp0%\\\" x %*",
            "..\\node \"%dp0%\\a.js\" %*",
            "%*",
        ] {
            assert_eq!(parse(other), None, "{other}");
        }
    }
}
