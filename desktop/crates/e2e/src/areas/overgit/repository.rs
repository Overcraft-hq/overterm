//! The repository a scenario's app opens in: its home made one, with the
//! person's git, its own identity and nothing of the person's configuration.
//! Every run through `overterm-platform`, in the isolated run's folders.

use overterm_platform::Folder;
use overterm_platform::process::{Cancel, Command, Processes, Run, find_program, warden};

use crate::{Given, Node, View};

/// Runs git in the run's home, as the scenario's ground.
pub struct Repository {
    processes: Processes,
    git: std::path::PathBuf,
    environment: overterm_platform::process::Environment,
    home: std::path::PathBuf,
}

impl Repository {
    /// The home made a repository on `main`, with one commit a subject.
    pub fn new(given: &Given, subjects: &[&str]) -> Result<Self, String> {
        let processes = Processes::new(warden::Guard::Nobody).map_err(|it| it.to_string())?;
        let home = given.platform().folders().path(Folder::Home).to_owned();
        let environment = given
            .platform()
            .environment()
            .with("GIT_CONFIG_GLOBAL", home.join(".no-gitconfig"))
            .with("GIT_CONFIG_NOSYSTEM", "1");
        let git = find_program("git", &environment).ok_or("no git on the PATH")?;
        let it = Self { processes, git, environment, home };
        it.git(&["init", "--quiet", "--initial-branch=main"])?;
        it.git(&["config", "user.name", "Test"])?;
        it.git(&["config", "user.email", "test@example.com"])?;
        for subject in subjects {
            it.commit(subject)?;
        }
        Ok(it)
    }

    pub fn git(&self, arguments: &[&str]) -> Result<String, String> {
        let command = Command::new(&self.git, self.environment.clone())
            .args(arguments.iter().copied())
            .directory(&self.home);
        let ended = self.processes.run(Run::new(command), &Cancel::new());
        let ended = ended.map_err(|it| format!("git {arguments:?}: {it}"))?;
        if !ended.succeeded() {
            let said = String::from_utf8_lossy(&ended.stderr);
            return Err(format!("git {arguments:?}: {said}"));
        }
        Ok(String::from_utf8_lossy(&ended.stdout).into_owned())
    }

    /// A file named after `subject`, committed with it.
    pub fn commit(&self, subject: &str) -> Result<(), String> {
        let name = subject.replace(' ', "-");
        std::fs::write(self.home.join(format!("{name}.txt")), format!("{subject}\n"))
            .map_err(|it| it.to_string())?;
        self.git(&["add", "--all"])?;
        self.git(&["commit", "--quiet", &format!("--message={subject}")])?;
        Ok(())
    }
}

/// Overgit's commit row that says `subject`.
pub fn commit_row(view: &View, subject: &str) -> Option<Node> {
    let rows = view.nodes().into_iter().filter(|it| it.id.starts_with("overgit.commit."));
    rows.into_iter().find(|it| it.text == subject).cloned()
}
