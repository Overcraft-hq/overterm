//! The browser's one row of chrome (Swift's `BrowserToolbar`): which of its
//! actions show as buttons and which wait in its two menus — ✦▾ (what an
//! agent is handed) and ⋯ (Develop). Every action is always in its menu; a
//! ticked one shows as a button too, in the person's order
//! (`browser.toolbarOrder`, each with its own switch).

/// The two menus at the row's end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Menu {
    /// ✦▾: Ask an Agent About This Page…, Pick an Element…
    Agent,
    /// ⋯: Web Inspector, Device Mode, Site Data, Open in Your Browser…
    Develop,
}

impl Menu {
    pub fn name(self) -> &'static str {
        match self {
            Menu::Agent => "agent",
            Menu::Develop => "develop",
        }
    }
}

/// An action that may show as a button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    AskAgent,
    PickElement,
    Screenshot,
    Inspector,
    DeviceMode,
    SiteData,
    OpenExternally,
    Extensions,
}

impl Action {
    /// Every action, in the default order.
    pub const ALL: [Action; 8] = [
        Action::AskAgent,
        Action::PickElement,
        Action::Screenshot,
        Action::Inspector,
        Action::DeviceMode,
        Action::SiteData,
        Action::OpenExternally,
        Action::Extensions,
    ];

    /// Its name in `browser.toolbarOrder`.
    pub fn name(self) -> &'static str {
        match self {
            Action::AskAgent => "askAgent",
            Action::PickElement => "pickElement",
            Action::Screenshot => "screenshot",
            Action::Inspector => "inspector",
            Action::DeviceMode => "deviceMode",
            Action::SiteData => "siteData",
            Action::OpenExternally => "openExternally",
            Action::Extensions => "extensions",
        }
    }

    pub fn from_name(name: &str) -> Option<Action> {
        Action::ALL.into_iter().find(|it| it.name() == name)
    }

    pub fn title(self) -> &'static str {
        match self {
            Action::AskAgent => "Ask an Agent About This Page",
            Action::PickElement => "Pick an Element for an Agent",
            Action::Screenshot => "Take a Screenshot",
            Action::Inspector => "Web Inspector",
            Action::DeviceMode => "Device Mode",
            Action::SiteData => "Site Data",
            Action::OpenExternally => "Open in Your Browser",
            Action::Extensions => "Extensions' buttons",
        }
    }

    /// Its switch in settings.json: shown as a button too.
    pub fn toggle_key(self) -> String {
        let name = self.name();
        let mut chars = name.chars();
        let first = chars.next().map(|c| c.to_ascii_uppercase()).unwrap_or_default();
        format!("browser.toolbar{first}{}", chars.as_str())
    }

    /// Shown as a button unless switched off: only the extensions' buttons
    /// — the rest wait in their menu, so the address has room.
    pub fn shown_by_default(self) -> bool {
        self == Action::Extensions
    }

    /// The menu it is always in.
    pub fn menu(self) -> Menu {
        match self {
            Action::AskAgent | Action::PickElement => Menu::Agent,
            _ => Menu::Develop,
        }
    }
}

/// The buttons that show, in the person's order: `order` is the setting's
/// list (unknown names passed over, ones it leaves out at the end), `shown`
/// an action's switch.
pub fn visible(order: &[impl AsRef<str>], shown: impl Fn(Action) -> bool) -> Vec<Action> {
    let mut ordered: Vec<Action> = Vec::new();
    for name in order {
        if let Some(action) = Action::from_name(name.as_ref())
            && !ordered.contains(&action)
        {
            ordered.push(action);
        }
    }
    for action in Action::ALL {
        if !ordered.contains(&action) {
            ordered.push(action);
        }
    }
    ordered.into_iter().filter(|it| shown(*it)).collect()
}

/// What one of the menus holds of the toolbar's actions, in the default
/// order — always, whether or not they also show as buttons.
pub fn actions_in(menu: Menu) -> Vec<Action> {
    Action::ALL.into_iter().filter(|it| it.menu() == menu).collect()
}

/// The actions that show only in a menu.
pub fn menu_only(order: &[impl AsRef<str>], shown: impl Fn(Action) -> bool) -> Vec<Action> {
    let visible = visible(order, shown);
    Action::ALL.into_iter().filter(|it| !visible.contains(it)).collect()
}
