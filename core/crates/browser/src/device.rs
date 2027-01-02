//! Device Mode (Swift's `BrowserDeviceMode`, `BrowserDevicePresets`,
//! `BrowserDeviceFit`, `BrowserDeviceUserAgent`) and the user agents a page
//! can be given (`BrowserUserAgents`): what a page is shown as — a device's
//! viewport, held upright or turned, its pixel ratio, its Safari's user
//! agent —, where it goes in the column and at what scale. Pure.

/// One row of Device Mode's device menu: a viewport in CSS pixels, held
/// upright, the device's pixel ratio, and which user agent its Safari is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preset {
    pub id: &'static str,
    pub title: &'static str,
    pub width: i64,
    pub height: i64,
    pub pixel_ratio: i64,
    pub user_agent: &'static str,
}

const fn preset(
    id: &'static str,
    title: &'static str,
    width: i64,
    height: i64,
    pixel_ratio: i64,
    user_agent: &'static str,
) -> Preset {
    Preset { id, title, width, height, pixel_ratio, user_agent }
}

/// The sizes Safari reports for each in portrait.
pub const PRESETS: [Preset; 7] = [
    preset("iPhoneSE", "iPhone SE", 375, 667, 2, "safariIPhone"),
    preset("iPhone", "iPhone", 393, 852, 3, "safariIPhone"),
    preset("iPhoneProMax", "iPhone Pro Max", 430, 932, 3, "safariIPhone"),
    preset("iPadMini", "iPad mini", 744, 1133, 2, "safariIPad"),
    preset("iPad", "iPad", 820, 1180, 2, "safariIPad"),
    // A Mac's two common widths.
    preset("laptop", "Laptop", 1280, 800, 2, "safariMac"),
    preset("desktop", "Desktop", 1920, 1080, 1, "safariMac"),
];

/// The row a size typed by hand is.
pub const CUSTOM: &str = "custom";
/// What Device Mode opens at.
pub const DEFAULT: &str = "iPhone";
/// A size typed by hand: no smaller than a watch, no larger than a big screen.
pub const SIZES: std::ops::RangeInclusive<i64> = 100..=4096;
pub const PIXEL_RATIOS: [i64; 3] = [1, 2, 3];

pub fn preset_of(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|it| it.id == id)
}

/// The page's `prefers-color-scheme`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorScheme {
    /// The window's own appearance, which follows Overterm's theme.
    #[default]
    Auto,
    Light,
    Dark,
}

impl ColorScheme {
    pub fn title(self) -> &'static str {
        match self {
            ColorScheme::Auto => "Follow Overterm",
            ColorScheme::Light => "Light",
            ColorScheme::Dark => "Dark",
        }
    }
}

/// Device Mode for one page: held for as long as the page lives, never saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mode {
    /// A preset's id, or [`CUSTOM`].
    pub preset_id: String,
    /// The size upright, in CSS pixels; [`Mode::viewport`] turns it.
    pub width: i64,
    pub height: i64,
    pub landscape: bool,
    pub pixel_ratio: i64,
    /// The device's Safari user agent rather than the page's own.
    pub device_user_agent: bool,
    pub color_scheme: ColorScheme,
    /// CSS print media.
    pub print_media: bool,
}

impl Default for Mode {
    fn default() -> Self {
        Self::new(preset_of(DEFAULT).expect("the default device"))
    }
}

impl Mode {
    pub fn new(preset: &Preset) -> Self {
        Self {
            preset_id: preset.id.to_owned(),
            width: preset.width,
            height: preset.height,
            landscape: false,
            pixel_ratio: preset.pixel_ratio,
            device_user_agent: false,
            color_scheme: ColorScheme::Auto,
            print_media: false,
        }
    }

    /// The page's viewport as shown: the size, turned when landscape.
    pub fn viewport(&self) -> (i64, i64) {
        if self.landscape { (self.height, self.width) } else { (self.width, self.height) }
    }

    pub fn preset(&self) -> Option<&'static Preset> {
        preset_of(&self.preset_id)
    }

    /// A preset chosen: its size and its pixel ratio; the orientation kept.
    pub fn choose(&mut self, preset: &Preset) {
        self.preset_id = preset.id.to_owned();
        self.width = preset.width;
        self.height = preset.height;
        self.pixel_ratio = preset.pixel_ratio;
    }

    /// A size typed by hand, as the viewport is shown: Custom from then on.
    /// False, and nothing changed, when it is out of [`SIZES`].
    pub fn set_custom(&mut self, width: i64, height: i64) -> bool {
        if !SIZES.contains(&width) || !SIZES.contains(&height) {
            return false;
        }
        if (width, height) == self.viewport() {
            return true;
        }
        self.preset_id = CUSTOM.to_owned();
        self.width = width;
        self.height = height;
        self.landscape = false;
        true
    }

    pub fn rotate(&mut self) {
        self.landscape = !self.landscape;
    }

    /// The user agent row the device's Safari is: the preset's; a custom
    /// size a phone's under 600 wide upright, else a tablet's.
    pub fn user_agent_id(&self) -> &'static str {
        if let Some(preset) = self.preset() {
            return preset.user_agent;
        }
        if self.width.min(self.height) < 600 { "safariIPhone" } else { "safariIPad" }
    }

    /// What the bar says the device is: "iPhone — 393 × 852".
    pub fn title(&self) -> String {
        let (width, height) = self.viewport();
        let name = self.preset().map_or("Custom", |it| it.title);
        format!("{name} — {width} × {height}")
    }

    /// A size field's text as a number of CSS pixels; none when it isn't one.
    pub fn size(text: &str) -> Option<i64> {
        let trimmed = text.trim_matches([' ', '\t']);
        // Swift's `Int(_:)` reads a sign, `+` too, and nothing else.
        let value: i64 = trimmed.parse().ok()?;
        SIZES.contains(&value).then_some(value)
    }
}

/// The space kept round the device while it fits.
pub const MARGIN: f64 = 12.0;
/// Never smaller than this: a page at a tenth is no page.
pub const MINIMUM_SCALE: f64 = 0.1;

/// Where the page goes in `area` and the scale it is drawn at
/// (`BrowserDeviceFit.layout`): 1 when it fits, else the largest that fits —
/// the frame's width whole points and the scale that width over the
/// viewport's exactly. Without a way to scale, 1 always: centred when it
/// fits, else its top left showing. The frame is AppKit's, its y from the
/// bottom: `(x, y, width, height)`.
pub fn fit(viewport: (f64, f64), area: (f64, f64), can_scale: bool) -> ((f64, f64, f64, f64), f64) {
    let (vw, vh) = viewport;
    let (aw, ah) = area;
    if vw <= 0.0 || vh <= 0.0 {
        return ((0.0, 0.0, aw, ah), 1.0);
    }
    let room = ((aw - 2.0 * MARGIN).max(1.0), (ah - 2.0 * MARGIN).max(1.0));
    let mut scale = 1.0;
    let mut size = (vw, vh);
    if can_scale && (vw > room.0 || vh > room.1) {
        let fit = MINIMUM_SCALE.max((room.0 / vw).min(room.1 / vh));
        let width = (vw * fit).floor().max(1.0);
        scale = width / vw;
        size = (width, (vh * scale).round());
    }
    let x = if size.0 <= aw { ((aw - size.0) / 2.0).floor() } else { 0.0 };
    let y = if size.1 <= ah { ((ah - size.1) / 2.0).floor() } else { ah - size.1 };
    ((x, y, size.0, size.1), scale)
}

/// What the bar says of the scale: none at 100%.
pub fn scale_text(scale: f64) -> Option<String> {
    (scale < 0.995).then(|| format!("{}% to fit", (scale * 100.0).round() as i64))
}

/// One user agent a page can be given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserAgent {
    pub id: &'static str,
    pub title: &'static str,
    pub value: String,
}

pub const CHROME_VERSION: &str = "143";
pub const FIREFOX_VERSION: &str = "146";
pub const FALLBACK_SAFARI_VERSION: &str = "26.2";
/// What iOS 26 and later freeze their version at in Safari's user agent.
pub const FROZEN_IOS_VERSION: &str = "18_6";
/// The longest typed one: a header line, not a document.
pub const MAX_LENGTH: usize = 1024;

/// Safari's Develop ▸ User Agent list, in its groups.
pub fn user_agents(safari: &str) -> Vec<Vec<UserAgent>> {
    let mac = "Macintosh; Intel Mac OS X 10_15_7";
    let windows = "Windows NT 10.0; Win64; x64";
    let webkit = "AppleWebKit/605.1.15 (KHTML, like Gecko)";
    let blink = "AppleWebKit/537.36 (KHTML, like Gecko)";
    let chrome = format!("Chrome/{CHROME_VERSION}.0.0.0 Safari/537.36");
    let ios = FROZEN_IOS_VERSION;
    let firefox = FIREFOX_VERSION;
    let row = |id, title, value: String| UserAgent { id, title, value };
    vec![
        vec![
            row(
                "safariMac",
                "Safari — macOS",
                format!("Mozilla/5.0 ({mac}) {webkit} Version/{safari} Safari/605.1.15"),
            ),
            row(
                "safariIPhone",
                "Safari — iOS — iPhone",
                format!(
                    "Mozilla/5.0 (iPhone; CPU iPhone OS {ios} like Mac OS X) {webkit} Version/{safari} Mobile/15E148 Safari/604.1"
                ),
            ),
            row(
                "safariIPad",
                "Safari — iPadOS — iPad",
                format!(
                    "Mozilla/5.0 (iPad; CPU OS {ios} like Mac OS X) {webkit} Version/{safari} Mobile/15E148 Safari/604.1"
                ),
            ),
        ],
        vec![
            row(
                "edgeMac",
                "Microsoft Edge — macOS",
                format!("Mozilla/5.0 ({mac}) {blink} {chrome} Edg/{CHROME_VERSION}.0.0.0"),
            ),
            row(
                "edgeWindows",
                "Microsoft Edge — Windows",
                format!("Mozilla/5.0 ({windows}) {blink} {chrome} Edg/{CHROME_VERSION}.0.0.0"),
            ),
        ],
        vec![
            row(
                "chromeMac",
                "Google Chrome — macOS",
                format!("Mozilla/5.0 ({mac}) {blink} {chrome}"),
            ),
            row(
                "chromeWindows",
                "Google Chrome — Windows",
                format!("Mozilla/5.0 ({windows}) {blink} {chrome}"),
            ),
        ],
        vec![
            row(
                "firefoxMac",
                "Firefox — macOS",
                format!(
                    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:{firefox}.0) Gecko/20100101 Firefox/{firefox}.0"
                ),
            ),
            row(
                "firefoxWindows",
                "Firefox — Windows",
                format!(
                    "Mozilla/5.0 ({windows}; rv:{firefox}.0) Gecko/20100101 Firefox/{firefox}.0"
                ),
            ),
        ],
    ]
}

/// Why a typed user agent can't be one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    TooLong,
    ControlCharacters,
}

impl Refused {
    pub fn message(self) -> String {
        match self {
            Refused::TooLong => {
                format!("A user agent is one header line: at most {MAX_LENGTH} characters.")
            }
            Refused::ControlCharacters => {
                "A user agent is one line, without tabs or line breaks.".to_owned()
            }
        }
    }
}

/// Typed text as a user agent: trimmed; none (WebKit's own) when empty.
pub fn custom(text: &str) -> Result<Option<String>, Refused> {
    use unicode_segmentation::UnicodeSegmentation as _;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.graphemes(true).count() > MAX_LENGTH {
        return Err(Refused::TooLong);
    }
    if trimmed.chars().any(crate::downloads::is_control) {
        return Err(Refused::ControlCharacters);
    }
    Ok(Some(trimmed.to_owned()))
}

/// `browser.userAgent`: what every page says it is when nothing else does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Choice {
    /// Safari's: sites that refuse an "embedded web view" see the browser they know.
    #[default]
    Safari,
    /// WebKit's own, as a bare web view says it.
    Overterm,
    /// The text in `browser.userAgentCustom`.
    Custom,
}

impl Choice {
    pub const ALL: [Choice; 3] = [Choice::Safari, Choice::Overterm, Choice::Custom];

    pub fn name(self) -> &'static str {
        match self {
            Choice::Safari => "safari",
            Choice::Overterm => "overterm",
            Choice::Custom => "custom",
        }
    }

    pub fn from_name(name: &str) -> Option<Choice> {
        Choice::ALL.into_iter().find(|it| it.name() == name)
    }
}

/// What a new page appends to WebKit's own agent, as Safari builds its own.
pub fn application_name(choice: Choice, safari: &str) -> Option<String> {
    (choice == Choice::Safari).then(|| format!("Version/{safari} Safari/605.1.15"))
}

/// The whole agent a page is given when nothing else says one: the custom
/// text, if chosen and it reads as one header line.
pub fn fallback(choice: Choice, text: &str) -> Option<String> {
    if choice != Choice::Custom {
        return None;
    }
    custom(text).ok().flatten()
}

/// The device's Safari while Device Mode is on with its user agent; else
/// what `develop` says (none, WebKit's own).
pub fn effective(develop: Option<&str>, device: Option<&Mode>, safari: &str) -> Option<String> {
    let Some(device) = device.filter(|it| it.device_user_agent) else {
        return develop.map(str::to_owned);
    };
    let id = device.user_agent_id();
    user_agents(safari)
        .into_iter()
        .flatten()
        .find(|it| it.id == id)
        .map(|it| it.value)
        .or_else(|| develop.map(str::to_owned))
}
