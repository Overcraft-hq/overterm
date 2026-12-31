//! Learning as you go (Swift's `Sources/Overterm/Onboarding`, its pure parts):
//! whether a launch is a fresh install's, an update's or one more of the same
//! ([`first_run`]); what a fresh install sets once ([`fresh_install`]); the
//! welcome sheet ([`welcome`]); the Start card's steps and tips
//! ([`start_state`]) and every sentence it says ([`start_text`]); the setup
//! check's rows ([`setup_check`]), and what it finds — where each agent's CLI
//! is, by the PATH and a few known places, looking and never running
//! ([`probe`]). When it is looked at is the app's.

pub mod first_run;
pub mod fresh_install;
pub mod probe;
pub mod setup_check;
pub mod setup_panels;
pub mod start_state;
pub mod start_text;
pub mod welcome;

pub use overterm_settings::schema::Section;

/// The agents a task can start, by the names Overterm keeps them under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Agent {
    Claude,
    Codex,
    Opencode,
    Pi,
    Gemini,
}

impl Agent {
    pub const ALL: [Agent; 5] =
        [Agent::Claude, Agent::Codex, Agent::Opencode, Agent::Pi, Agent::Gemini];

    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
            Agent::Opencode => "opencode",
            Agent::Pi => "pi",
            Agent::Gemini => "gemini",
        }
    }

    pub fn from_name(name: &str) -> Option<Agent> {
        Self::ALL.into_iter().find(|it| it.name() == name)
    }

    /// As a person reads it.
    pub fn product_name(self) -> &'static str {
        match self {
            Agent::Claude => "Claude Code",
            Agent::Codex => "Codex",
            Agent::Opencode => "opencode",
            Agent::Pi => "pi",
            Agent::Gemini => "Gemini CLI",
        }
    }
}

/// The sidebar's panels, by the names Overterm keeps them under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Panel {
    Files,
    Git,
    Sessions,
    Snippets,
    Api,
    Notes,
    Database,
    Docker,
    Kubernetes,
    Terraform,
    Browser,
    Tabs,
}

impl Panel {
    pub const ALL: [Panel; 12] = [
        Panel::Files,
        Panel::Git,
        Panel::Sessions,
        Panel::Snippets,
        Panel::Api,
        Panel::Notes,
        Panel::Database,
        Panel::Docker,
        Panel::Kubernetes,
        Panel::Terraform,
        Panel::Browser,
        Panel::Tabs,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Panel::Files => "files",
            Panel::Git => "git",
            Panel::Sessions => "sessions",
            Panel::Snippets => "snippets",
            Panel::Api => "api",
            Panel::Notes => "notes",
            Panel::Database => "database",
            Panel::Docker => "docker",
            Panel::Kubernetes => "kubernetes",
            Panel::Terraform => "terraform",
            Panel::Browser => "browser",
            Panel::Tabs => "tabs",
        }
    }

    pub fn from_name(name: &str) -> Option<Panel> {
        Self::ALL.into_iter().find(|it| it.name() == name)
    }

    /// As the rail and Settings say it.
    pub fn title(self) -> String {
        match self {
            Panel::Git => "Overgit".into(),
            Panel::Api => "API".into(),
            other => {
                let name = other.name();
                name[..1].to_uppercase() + &name[1..]
            }
        }
    }

    /// The switch that shows it; none for Files and Overgit, always there.
    pub fn toggle_key(self) -> Option<&'static str> {
        match self {
            Panel::Api => Some("api.enabled"),
            Panel::Notes => Some("notes.enabled"),
            Panel::Database => Some("database.enabled"),
            Panel::Docker => Some("docker.enabled"),
            Panel::Kubernetes => Some("kubernetes.enabled"),
            Panel::Terraform => Some("terraform.enabled"),
            Panel::Browser => Some("browser.enabled"),
            Panel::Tabs => Some("general.verticalTabs"),
            Panel::Sessions => Some("general.sessions"),
            Panel::Snippets => Some("general.snippets"),
            Panel::Files | Panel::Git => None,
        }
    }
}

/// Notifications as the system says now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NotificationPermission {
    /// Never asked: the system's question is still to come.
    NotAsked,
    Allowed,
    Denied,
}

/// A command that runs this long, in seconds, tells its tab when it ends
/// (Swift's `TabActivity.longCommand`).
pub const LONG_COMMAND_SECONDS: u64 = 10;

/// How long the login shell is given to say its PATH (Swift's
/// `ShellEnvironment.timeout`).
pub const SHELL_TIMEOUT_SECONDS: u64 = 10;
