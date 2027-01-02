//! The welcome sheet a fresh install opens with, once (Swift's `Welcome`):
//! which panels the person uses and which theme. Every choice is the setting
//! itself, written as it is ticked.

use overterm_settings::value::Value;

use crate::Panel;
use crate::fresh_install::{DARK_THEME, LIGHT_THEME};
use crate::start_text::Theme;

/// The panels offered, the tools first.
pub const PANELS: [Panel; 10] = [
    Panel::Docker,
    Panel::Kubernetes,
    Panel::Terraform,
    Panel::Database,
    Panel::Api,
    Panel::Notes,
    Panel::Browser,
    Panel::Sessions,
    Panel::Snippets,
    Panel::Tabs,
];

/// Kept in the app's own file once the sheet was offered: never again by itself.
pub const SHOWN_KEY: &str = "onboarding.welcomeShown";

pub const TITLE: &str = "Welcome to Overterm";
pub const PANELS_TITLE: &str = "What do you use?";
pub const PANELS_LINE: &str = "Pick the panels for your sidebar. Settings changes them any time.";
pub const LOOKING: &str = "Looking for your tools on this Mac…";
pub const NOT_FOUND: &str = "Not found on this Mac";
pub const THEME_TITLE: &str = "How should it look?";
pub const MORE_THEMES: &str = "More Themes…";
pub const CHECK_SETUP: &str = "Check Setup…";
pub const DONE: &str = "Continue";

/// One line under a panel's name: what it is for.
pub fn line(panel: Panel) -> String {
    match panel {
        Panel::Docker => "Containers, images and Compose stacks".into(),
        Panel::Kubernetes => "Clusters, pods, logs and port-forwards".into(),
        Panel::Terraform => "Plans and applies, production guarded".into(),
        Panel::Database => "Postgres, MySQL, Redis, MongoDB, Kafka and more".into(),
        Panel::Api => "Requests in Bruno's files, gRPC and GraphQL".into(),
        Panel::Notes => "Your Obsidian vault beside the terminal".into(),
        Panel::Sessions => "Your agents' conversations, to pick back up".into(),
        Panel::Snippets => "Commands you keep, typed in with a key".into(),
        Panel::Tabs => "Every tab down a column, with its branch, pull request and ports".into(),
        Panel::Browser => {
            "Every page this window can show, its servers and pinned addresses".into()
        }
        Panel::Files | Panel::Git => panel.title(),
    }
}

/// The three looks offered: the Catppuccin pair, following the system or held
/// to one side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ThemeChoice {
    System,
    Dark,
    Light,
}

impl ThemeChoice {
    pub const ALL: [ThemeChoice; 3] = [ThemeChoice::System, ThemeChoice::Dark, ThemeChoice::Light];

    pub fn name(self) -> &'static str {
        match self {
            ThemeChoice::System => "system",
            ThemeChoice::Dark => "dark",
            ThemeChoice::Light => "light",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            ThemeChoice::System => "Match macOS",
            ThemeChoice::Dark => "Dark",
            ThemeChoice::Light => "Light",
        }
    }

    /// The themes its preview draws.
    pub fn themes(self) -> Vec<&'static str> {
        match self {
            ThemeChoice::System => vec![DARK_THEME, LIGHT_THEME],
            ThemeChoice::Dark => vec![DARK_THEME],
            ThemeChoice::Light => vec![LIGHT_THEME],
        }
    }

    /// The settings it writes, as Settings ▸ Themes writes them; none is a
    /// setting taken back to its default.
    pub fn settings(self) -> Vec<(&'static str, Option<Value>)> {
        let theme = |name: &str| Some(Value::String(name.into()));
        match self {
            ThemeChoice::System => vec![
                ("appearance.theme", theme(DARK_THEME)),
                ("appearance.themeLight", theme(LIGHT_THEME)),
                ("appearance.followSystemAppearance", Some(Value::Bool(true))),
            ],
            ThemeChoice::Dark => vec![
                ("appearance.theme", theme(DARK_THEME)),
                ("appearance.followSystemAppearance", None),
            ],
            ThemeChoice::Light => vec![
                ("appearance.theme", theme(LIGHT_THEME)),
                ("appearance.followSystemAppearance", None),
            ],
        }
    }

    /// The choice the settings amount to, if one of the three.
    pub fn current(dark: &str, light: &str, follows: bool) -> Option<ThemeChoice> {
        if follows {
            return (dark == DARK_THEME && light == LIGHT_THEME).then_some(ThemeChoice::System);
        }
        match dark {
            DARK_THEME => Some(ThemeChoice::Dark),
            LIGHT_THEME => Some(ThemeChoice::Light),
            _ => None,
        }
    }
}

/// Under the three when none of them is in force: what is.
pub fn theme_note(theme: &Theme) -> Option<String> {
    if ThemeChoice::current(&theme.dark, &theme.light, theme.follows).is_some() {
        return None;
    }
    if theme.dark.is_empty() && theme.ghostty_config {
        return Some(
            "Your Ghostty config sets the theme now; one picked here is used instead.".into(),
        );
    }
    if theme.dark.is_empty() {
        return None;
    }
    let names = if theme.follows && !theme.light.is_empty() {
        format!("{} / {}", theme.dark, theme.light)
    } else {
        theme.dark.clone()
    };
    Some(format!("Now: {names}."))
}
