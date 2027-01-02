//! Where the pages' tabs go (Swift's `BrowserTabRow`): Safari's compact
//! tabs — the pages fill the toolbar's row and the one showing *is* the
//! address field, its site's domain at rest —, the address with the pages
//! beside it, or a row of their own under the toolbar; folded into an
//! `N ▾` menu when the browser is narrow.

use crate::url::Url;

/// `browser.tabRow`. The stored values are kept: `compact` was the address
/// with the pages beside it and is Safari's compact tabs now, that
/// arrangement kept as `split`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Row {
    /// One row, Safari's compact tabs: the pages fill it, the one showing is the address.
    Compact,
    /// One row: the address, then the pages, then the menus.
    Split,
    /// The pages in a row of their own under the toolbar.
    Separate,
}

impl Row {
    pub const ALL: [Row; 3] = [Row::Compact, Row::Split, Row::Separate];

    pub fn name(self) -> &'static str {
        match self {
            Row::Compact => "compact",
            Row::Split => "split",
            Row::Separate => "separate",
        }
    }

    pub fn from_name(name: &str) -> Option<Row> {
        Row::ALL.into_iter().find(|it| it.name() == name)
    }

    pub fn label(self) -> &'static str {
        match self {
            Row::Compact => "Compact: the page showing is the address",
            Row::Split => "The address, then the pages beside it",
            Row::Separate => "In a row of their own, under the toolbar",
        }
    }
}

/// `browser.tabFold`: when the pages fold into `N ▾`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fold {
    /// Below [`FOLD_WIDTH`] points.
    Auto,
    Always,
    Never,
}

impl Fold {
    pub const ALL: [Fold; 3] = [Fold::Auto, Fold::Always, Fold::Never];

    pub fn name(self) -> &'static str {
        match self {
            Fold::Auto => "auto",
            Fold::Always => "always",
            Fold::Never => "never",
        }
    }

    pub fn from_name(name: &str) -> Option<Fold> {
        Fold::ALL.into_iter().find(|it| it.name() == name)
    }

    pub fn label(self) -> &'static str {
        match self {
            Fold::Auto => "When the browser is narrow",
            Fold::Always => "Always",
            Fold::Never => "Never",
        }
    }
}

/// How the pages are laid out now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layout {
    /// The strip under the toolbar.
    Separate,
    /// The strip in the toolbar's row, after the address.
    Inline,
    /// One `N ▾` button in the toolbar's row.
    Folded,
    /// Compact: the pages fill the row, the one showing the address.
    Compact,
    /// Compact, the other pages folded into `N ▾`: the address alone in the row.
    CompactFolded,
    /// No pages: the rail's vertical tabs have them — only the address, centred.
    AddressOnly,
}

impl Layout {
    pub fn name(self) -> &'static str {
        match self {
            Layout::Separate => "separate",
            Layout::Inline => "inline",
            Layout::Folded => "folded",
            Layout::Compact => "compact",
            Layout::CompactFolded => "compactFolded",
            Layout::AddressOnly => "addressOnly",
        }
    }

    /// Whether the address rests as its site's domain until clicked.
    pub fn rests_as_domain(self) -> bool {
        matches!(self, Layout::Compact | Layout::CompactFolded)
    }
}

/// What `browser.tabLayout` leaves the row (Swift's `BrowserTabLayout.RowPages`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowPages {
    /// As `browser.tabRow` and `browser.tabFold` say.
    AsSet,
    /// None: the row shows only the address.
    None,
    /// Folded into `N ▾`: the sidebar would have them, but its Browser
    /// panel isn't on screen — the pages never become unreachable.
    Folded,
}

/// Narrower than this, `auto` folds the pages: pills under it leave the
/// address and the titles too short to read.
pub const FOLD_WIDTH: f64 = 600.0;

/// What the row leaves the pages beside the address (42% of it) and the
/// buttons: ‹ ›, then ✦ ⋯ ⤢ × and a tool or two.
pub fn room_for_pages(width: f64) -> f64 {
    width * 0.58 - 230.0
}

/// What `pages` tabs need at least: each 90 pt (a pinned one less), the
/// strip's margins and +.
pub fn pages_need(pages: usize) -> f64 {
    pages.max(1) as f64 * 92.0 + 40.0
}

/// What the row is laid out from.
#[derive(Clone, Debug, PartialEq)]
pub struct Room {
    pub width: f64,
    pub pages: usize,
    pub active: i64,
    pub pinned: Vec<bool>,
    /// What compact's tabs have between ‹ › and the buttons (it decides
    /// their fold); `width` when none.
    pub row_width: Option<f64>,
}

impl Room {
    /// The browser's width, one page.
    pub fn new(width: f64) -> Room {
        Room { width, pages: 1, active: 0, pinned: Vec::new(), row_width: None }
    }
}

/// How the pages are laid out.
pub fn layout(row: Row, fold: Fold, room: &Room) -> Layout {
    match row {
        Row::Compact => {
            let plan = compact(
                room.row_width.unwrap_or(room.width),
                room.pages,
                room.active,
                &room.pinned,
                fold,
            );
            if plan.folded { Layout::CompactFolded } else { Layout::Compact }
        }
        Row::Separate => {
            if fold == Fold::Always {
                Layout::Folded
            } else {
                Layout::Separate
            }
        }
        Row::Split => {
            let fits = room_for_pages(room.width) >= pages_need(room.pages);
            match fold {
                Fold::Always => Layout::Folded,
                Fold::Never if fits => Layout::Inline,
                Fold::Never => Layout::Separate,
                Fold::Auto if room.width < FOLD_WIDTH || !fits => Layout::Folded,
                Fold::Auto => Layout::Inline,
            }
        }
    }
}

/// The layout with `browser.tabLayout` over it: the row's pages as set,
/// none (the address alone, centred), or folded.
pub fn layout_over(set: Layout, pages: RowPages) -> Layout {
    match pages {
        RowPages::AsSet => set,
        RowPages::None => Layout::AddressOnly,
        // Compact keeps its address, the other pages in `N ▾`.
        RowPages::Folded if set.rests_as_domain() => Layout::CompactFolded,
        RowPages::Folded => Layout::Folded,
    }
}

/// The fold button's words: the pages counted.
pub fn fold_title(pages: usize) -> String {
    format!("{pages} ▾")
}

// MARK: Compact (Safari's compact tabs)

/// + at the row's end.
pub const PLUS_WIDTH: f64 = 26.0;
/// The gap between tabs.
pub const TAB_GAP: f64 = 2.0;
/// The page showing at least: 120 pt of its domain, its ✦ / 🔒 and ↻.
pub const ACTIVE_MINIMUM: f64 = 180.0;
/// A page not showing with its title; narrower, its mark alone.
pub const TITLED_MINIMUM: f64 = 90.0;
pub const ICON_WIDTH: f64 = 34.0;
/// The page showing's share against another's: a little more, as Safari gives it.
pub const ACTIVE_SHARE: f64 = 1.3;

/// A page's tab in the compact row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TabStyle {
    /// The page showing: the address field.
    Address,
    /// Favicon, title, × on hover.
    Titled,
    /// Its mark alone (a pinned page's always).
    Icon,
    /// In `N ▾`, not in the row.
    Folded,
}

impl TabStyle {
    pub fn name(self) -> &'static str {
        match self {
            TabStyle::Address => "address",
            TabStyle::Titled => "titled",
            TabStyle::Icon => "icon",
            TabStyle::Folded => "folded",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompactPlan {
    /// Each page's width, in order (0 when folded).
    pub widths: Vec<f64>,
    pub styles: Vec<TabStyle>,
    /// The other pages in `N ▾`.
    pub folded: bool,
}

/// The compact row's tabs in `width` (between ‹ › and the buttons, +
/// included): with one page it spans the row; with more they share it
/// evenly, the page showing a little more — at least [`ACTIVE_MINIMUM`] —,
/// titled while each keeps [`TITLED_MINIMUM`], then their marks alone, then
/// folded into `N ▾` (`never` keeps the marks however narrow, `always`
/// folds). A pinned page is always its mark.
pub fn compact(width: f64, pages: usize, active: i64, pinned: &[bool], fold: Fold) -> CompactPlan {
    let count = pages.max(1);
    let active = active.clamp(0, count as i64 - 1) as usize;
    let is_pinned: Vec<bool> =
        (0..count).map(|it| pinned.get(it).copied().unwrap_or(false)).collect();
    let room = (width - PLUS_WIDTH - TAB_GAP * (count - 1) as f64).max(0.0);
    let plan = |active_width: f64, other: f64, style: TabStyle| {
        let folded = style == TabStyle::Folded;
        CompactPlan {
            widths: (0..count)
                .map(|it| {
                    if it == active {
                        active_width
                    } else if folded {
                        0.0
                    } else if is_pinned[it] {
                        ICON_WIDTH
                    } else {
                        other
                    }
                })
                .collect(),
            styles: (0..count)
                .map(|it| {
                    if it == active {
                        TabStyle::Address
                    } else if folded {
                        TabStyle::Folded
                    } else if is_pinned[it] {
                        TabStyle::Icon
                    } else {
                        style
                    }
                })
                .collect(),
            folded,
        }
    };
    let folded = plan((width - PLUS_WIDTH).max(0.0), 0.0, TabStyle::Folded);
    if count == 1 {
        return plan(room, 0.0, TabStyle::Titled);
    }
    if fold == Fold::Always {
        return folded;
    }
    let pinned_others = (0..count).filter(|it| *it != active && is_pinned[*it]).count() as f64;
    let others = (count - 1) as f64 - pinned_others;
    let free = room - pinned_others * ICON_WIDTH;
    if others == 0.0 {
        if free >= ACTIVE_MINIMUM || fold == Fold::Never {
            return plan(free.max(0.0), 0.0, TabStyle::Titled);
        }
        return folded;
    }
    let mut active_width = free / (others + ACTIVE_SHARE) * ACTIVE_SHARE;
    let mut other = free / (others + ACTIVE_SHARE);
    if active_width < ACTIVE_MINIMUM {
        active_width = ACTIVE_MINIMUM;
        other = (free - active_width) / others;
    }
    if other >= TITLED_MINIMUM {
        return plan(active_width, other, TabStyle::Titled);
    }
    let beside_icons = free - others * ICON_WIDTH;
    if beside_icons >= ACTIVE_MINIMUM || fold == Fold::Never {
        return plan(beside_icons.max(0.0), ICON_WIDTH, TabStyle::Icon);
    }
    folded
}

// MARK: The domain at rest

/// The common suffixes of two labels (`co.uk`), so `bbc.co.uk` keeps its name.
const TWO_PART_SUFFIXES: &[&str] = &[
    "co.uk",
    "org.uk",
    "ac.uk",
    "gov.uk",
    "me.uk",
    "ltd.uk",
    "plc.uk",
    "co.jp",
    "ne.jp",
    "or.jp",
    "ac.jp",
    "com.au",
    "net.au",
    "org.au",
    "edu.au",
    "gov.au",
    "co.nz",
    "org.nz",
    "com.br",
    "com.tr",
    "gen.tr",
    "org.tr",
    "edu.tr",
    "gov.tr",
    "com.cn",
    "com.hk",
    "com.sg",
    "com.mx",
    "com.ar",
    "co.in",
    "co.za",
    "co.kr",
    "com.tw",
    "github.io",
    "gitlab.io",
    "pages.dev",
    "vercel.app",
    "netlify.app",
    "herokuapp.com",
    "azurewebsites.net",
    "cloudfront.net",
    "amazonaws.com",
    "appspot.com",
    "web.app",
    "firebaseapp.com",
];

/// What the address shows at rest: the registrable domain — `github.com`
/// for `https://gist.github.com/x` —, a local server's host and port, an
/// IDN in its own letters, a file's name; nothing without an address.
pub fn domain(url: Option<&Url>) -> String {
    let Some(url) = url else { return String::new() };
    if url.is_file() {
        return url.last_path_component();
    }
    let Some(raw_host) = url.host() else { return url.as_str().to_owned() };
    let host = raw_host.to_lowercase().trim_matches(['[', ']', '.']).to_owned();
    let port = url.port().map(|it| format!(":{it}")).unwrap_or_default();
    let labels: Vec<&str> = host.split('.').filter(|it| !it.is_empty()).collect();
    let is_ip = host.contains(':') || labels.iter().all(|it| it.chars().all(char::is_numeric));
    if is_ip
        || labels.len() < 2
        || host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
    {
        let shown = if host.contains(':') { format!("[{host}]") } else { host.clone() };
        return shown + &port;
    }
    // The registrable part: the last two labels, three under a known two-part suffix.
    let last_two = labels[labels.len() - 2..].join(".");
    let keep =
        if labels.len() >= 3 && TWO_PART_SUFFIXES.contains(&last_two.as_str()) { 3 } else { 2 };
    let registrable: Vec<String> =
        labels[labels.len() - keep..].iter().map(|it| unicode(it)).collect();
    // A port says which server: kept, as for a local one.
    registrable.join(".") + &port
}

/// A label in its own letters: `xn--` Punycode decoded (RFC 3492); as it
/// was if it isn't.
pub fn unicode(label: &str) -> String {
    let Some(encoded) = label.strip_prefix("xn--") else { return label.to_owned() };
    let input: Vec<char> = encoded.chars().collect();
    let (mut output, rest): (Vec<char>, &[char]) = match input.iter().rposition(|c| *c == '-') {
        Some(dash) => (input[..dash].to_vec(), &input[dash + 1..]),
        None => (Vec::new(), &input[..]),
    };
    const BASE: i64 = 36;
    const T_MIN: i64 = 1;
    const T_MAX: i64 = 26;
    const SKEW: i64 = 38;
    const DAMP: i64 = 700;
    let digit = |c: char| -> Option<i64> {
        match c {
            '0'..='9' => Some(c as i64 - 22),
            'A'..='Z' => Some(c as i64 - 65),
            'a'..='z' => Some(c as i64 - 97),
            _ => None,
        }
    };
    let adapt = |delta: i64, points: i64, first: bool| -> i64 {
        let mut delta = if first { delta / DAMP } else { delta / 2 };
        delta += delta / points;
        let mut k = 0;
        while delta > ((BASE - T_MIN) * T_MAX) / 2 {
            delta /= BASE - T_MIN;
            k += BASE;
        }
        k + (BASE - T_MIN + 1) * delta / (delta + SKEW)
    };
    let (mut n, mut i, mut bias) = (128_i64, 0_i64, 72_i64);
    let mut index = 0;
    while index < rest.len() {
        let old_i = i;
        let mut w = 1;
        let mut k = BASE;
        loop {
            let Some(d) = rest.get(index).copied().and_then(digit) else { return label.to_owned() };
            index += 1;
            i += d * w;
            let t = if k <= bias {
                T_MIN
            } else if k >= bias + T_MAX {
                T_MAX
            } else {
                k - bias
            };
            if d < t {
                break;
            }
            w *= BASE - t;
            k += BASE;
            if i > 0x10FFFF || w > 0x10FFFF {
                return label.to_owned();
            }
        }
        let points = output.len() as i64 + 1;
        bias = adapt(i - old_i, points, old_i == 0);
        n += i / points;
        i %= points;
        let Some(scalar) = u32::try_from(n).ok().and_then(char::from_u32) else {
            return label.to_owned();
        };
        output.insert(i as usize, scalar);
        i += 1;
    }
    output.into_iter().collect()
}
