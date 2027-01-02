//! Whether a tab's agents can see a page (Swift's `BrowserAccess`): shown on
//! the page's own tab as ✦ (they can) or 🔒 (no agent can), switched there.
//! A locked page is the window's — it stays when you switch tabs; unlocked,
//! it is its tab's. Which a new page starts as is `browser.newPageAccess`.

use crate::url::Url;

/// `browser.newPageAccess`: what a new page starts as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum NewPage {
    /// A page a tab opens (a link, a server, the panel, the column's + and
    /// ⌘T) agents can see; one opened in the full size, locked.
    #[default]
    Tab,
    /// Every new page locked, but an agent's own.
    Locked,
    /// Every new page open to the tab's agents.
    Open,
    /// Open, but an agent's first call on it is asked first.
    Ask,
}

impl NewPage {
    pub const ALL: [NewPage; 4] = [NewPage::Tab, NewPage::Locked, NewPage::Open, NewPage::Ask];

    pub fn name(self) -> &'static str {
        match self {
            NewPage::Tab => "tab",
            NewPage::Locked => "locked",
            NewPage::Open => "open",
            NewPage::Ask => "ask",
        }
    }

    pub fn from_name(name: &str) -> Option<NewPage> {
        NewPage::ALL.into_iter().find(|it| it.name() == name)
    }

    pub fn label(self) -> &'static str {
        match self {
            NewPage::Tab => "Agents can see pages a tab opens; one opened full size is locked",
            NewPage::Locked => "Every new page starts locked",
            NewPage::Open => "Every new page starts open to the tab's agents",
            NewPage::Ask => "Ask at an agent's first call on a page",
        }
    }
}

/// Where a new page came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Origin {
    /// A tab's: a link from its terminal, a server, the column's + or ⌘T.
    Tab,
    /// Opened in the full size: its + or ⌘T, an address typed there.
    Full,
    /// An agent's own `browser_tab_new`: always its tab's, or the agent
    /// couldn't use the page it just made.
    Agent,
}

/// What a new page starts as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Start {
    Open,
    Locked,
    /// Open, its first agent call asked.
    AskFirst,
}

impl Start {
    pub fn name(self) -> &'static str {
        match self {
            Start::Open => "open",
            Start::Locked => "locked",
            Start::AskFirst => "askFirst",
        }
    }
}

pub fn start(setting: NewPage, origin: Origin) -> Start {
    if origin == Origin::Agent {
        return Start::Open;
    }
    match setting {
        NewPage::Tab if origin == Origin::Full => Start::Locked,
        NewPage::Tab | NewPage::Open => Start::Open,
        NewPage::Locked => Start::Locked,
        NewPage::Ask => Start::AskFirst,
    }
}

/// The chip's tooltip.
pub fn chip_tip(locked: bool) -> &'static str {
    if locked {
        "Locked: no agent can see this page, and it stays when you switch tabs. Click to let this tab's agents see it."
    } else {
        "This tab's agents can see this page. Click to lock it: no agent sees it, and it stays when you switch tabs."
    }
}

/// The verb that switches it, as a menu item or ⌘K row says it: out of a
/// tab with an agent, that its agents lose it; into one, that they get it.
pub fn toggle_title(locked: bool, tab_has_agent: bool) -> &'static str {
    if locked {
        "Unlock — agents in this tab will be able to see it"
    } else if tab_has_agent {
        "Lock — agents in this tab will no longer see it"
    } else {
        "Lock — no agent can see it"
    }
}

/// The question at an agent's first call on a page that asks first.
pub const ASK_TITLE: &str = "Let the agent use this page?";

/// What the question says.
pub fn ask_detail(asker: &str) -> String {
    format!(
        "{asker} wants to use this page: read it, click, type, run scripts. Allow to let this tab's agents see it; Lock to keep every agent off it."
    )
}

/// What an agent's call reads while the page showing is locked (Swift's
/// `BrowserKeptPage.agentRefusal`).
pub const KEPT_REFUSAL: &str = "That page is locked and isn't available to agents. The person is looking at it now; browser_tabs lists this tab's own pages, browser_tab_select shows one of them and browser_tab_new opens one.";

/// What `browser_tabs` adds while a locked page shows: its own pages are
/// listed, the locked one never.
pub const KEPT_TABS_NOTE: &str =
    "The page showing is locked and isn't available to agents: these are this tab's own pages.";

/// The tools an agent may still call while a locked page shows: they list,
/// open, pick or close the tab's own pages, never the locked one —
/// `browser_network` only when it names one of them.
pub fn allows_while_kept(tool: &str, names_a_tab: bool) -> bool {
    match tool {
        "browser_tabs" | "browser_tab_new" | "browser_tab_select" | "browser_tab_close" => true,
        "browser_network" => names_a_tab,
        _ => false,
    }
}

/// What a call reads when its page changed while it waited (a question,
/// the gate): nothing is done on another page at that index.
pub const PAGES_CHANGED: &str = "The pages changed while the call waited: nothing was done. browser_tabs lists them as they are now.";

/// What a call reads when the person locked the page at the question.
pub const LOCKED_AT_ASK: &str =
    "The person locked this page: no agent can see it. browser_tabs lists this tab's other pages.";

// MARK: The session

/// What the person gave a page that a session keeps (Swift's
/// `BrowserPageMark`): a name, a pin, whether it was suspended, its profile;
/// each absent when not set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageMark {
    pub title: Option<String>,
    pub pinned: Option<bool>,
    pub suspended: Option<bool>,
    pub profile: Option<String>,
}

impl PageMark {
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.pinned != Some(true)
            && self.suspended != Some(true)
            && self.profile.is_none()
    }
}

/// What the session file keeps of a browser's pages (Swift's
/// `BrowserPageSession`): their addresses, which showed, whether it was
/// open, each page's marks — absent when no page has one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageSession {
    pub pages: Vec<String>,
    pub active: i64,
    pub open: bool,
    pub marks: Option<Vec<PageMark>>,
}

/// A session's pages that still read as URLs (Swift's `BrowserSavedPages`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedPages {
    pub urls: Vec<Url>,
    pub active: usize,
    /// In `urls`' order; empty when no page has one.
    pub marks: Vec<PageMark>,
}

impl SavedPages {
    /// The marks of the page at `index`: none when there are none.
    pub fn mark(&self, index: usize) -> PageMark {
        self.marks.get(index).cloned().unwrap_or_default()
    }

    /// The session file's words for them: absent when no page has a mark.
    pub fn saved_marks(&self) -> Option<Vec<PageMark>> {
        if self.marks.iter().all(PageMark::is_empty) { None } else { Some(self.marks.clone()) }
    }
}

impl PageSession {
    /// The addresses that still read as URLs, and which shows among them;
    /// each kept with its own marks.
    pub fn restorable(&self) -> Option<SavedPages> {
        let mut urls = Vec::new();
        let mut kept = Vec::new();
        for (index, text) in self.pages.iter().enumerate() {
            let Some(url) = Url::parse(text) else { continue };
            urls.push(url);
            kept.push(
                self.marks.as_ref().and_then(|it| it.get(index)).cloned().unwrap_or_default(),
            );
        }
        if urls.is_empty() {
            return None;
        }
        let active = self.active.clamp(0, urls.len() as i64 - 1) as usize;
        let marks = if kept.iter().all(PageMark::is_empty) { Vec::new() } else { kept };
        Some(SavedPages { urls, active, marks })
    }
}

/// A saved session's window pages — the retired Browser Page's — and its
/// kept pages as one list of locked pages: the kept ones first, then the
/// Browser Page's, nothing lost; the page that showed is the Browser
/// Page's if it was open, else the kept one that showed. And whether the
/// full size was open.
pub fn migrate(
    browser_page: Option<&PageSession>,
    kept: Option<&PageSession>,
) -> (Option<PageSession>, bool) {
    let full_size = browser_page.is_some_and(|it| it.open);
    let kept_pages = kept.and_then(PageSession::restorable);
    let Some(window_pages) = browser_page.and_then(PageSession::restorable) else {
        return (kept.cloned(), full_size);
    };
    let text = |urls: &[Url]| urls.iter().map(|it| it.as_str().to_owned()).collect::<Vec<_>>();
    let Some(kept_pages) = kept_pages else {
        let session = PageSession {
            pages: text(&window_pages.urls),
            active: window_pages.active as i64,
            open: full_size,
            marks: window_pages.saved_marks(),
        };
        return (Some(session), full_size);
    };
    let mut pages = text(&kept_pages.urls);
    pages.extend(text(&window_pages.urls));
    let mut marks: Vec<PageMark> =
        (0..kept_pages.urls.len()).map(|it| kept_pages.mark(it)).collect();
    marks.extend((0..window_pages.urls.len()).map(|it| window_pages.mark(it)));
    let active =
        if full_size { kept_pages.urls.len() + window_pages.active } else { kept_pages.active };
    let open = full_size || kept.is_some_and(|it| it.open);
    let marks = if marks.iter().all(PageMark::is_empty) { None } else { Some(marks) };
    (Some(PageSession { pages, active: active as i64, open, marks }), full_size)
}
