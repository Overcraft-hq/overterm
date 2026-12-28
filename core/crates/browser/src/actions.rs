//! What agents did on a page (Swift's `BrowserAgentActions`): every browser
//! tool a pane's agent called on it, as the Agent tab lists it — what
//! (`click e3 “Save”`, `type into e5 “Password”: ‹hidden›`), who asked, and
//! whether it was done, refused or failed. Memory only, bounded; what an
//! agent typed is masked whole in a secret field, and every text goes
//! through the agents' scrub first. Pure but for the clock the caller gives.

use serde_json::{Map, Value};

use crate::agent::is_secret_field;

/// Rows kept a page; older ones are dropped and counted.
pub const LIMIT: usize = 500;
/// An evaluate's script at most, on one line.
pub const SCRIPT_LENGTH: usize = 200;
/// Typed text, an address, a name at most.
pub const TEXT_LENGTH: usize = 80;
/// What a field's typed text shows when it is a secret's.
pub const HIDDEN: &str = "‹hidden›";
/// How long the ring stays over the element, fading at the end, in ms.
pub const RING_MS: u64 = 1200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// The person declined, nobody answered, or a setting refused it.
    Refused(String),
    /// The tool ran and failed, or the call was malformed.
    Failed(String),
}

impl Outcome {
    pub fn words(&self) -> &'static str {
        match self {
            Outcome::Done => "done",
            Outcome::Refused(_) => "refused",
            Outcome::Failed(_) => "failed",
        }
    }

    pub fn reason(&self) -> Option<&str> {
        match self {
            Outcome::Done => None,
            Outcome::Refused(why) | Outcome::Failed(why) => (!why.is_empty()).then_some(why),
        }
    }

    /// A call's outcome from what its tool said: refused where the words say
    /// nobody allowed it, failed where it failed otherwise.
    pub fn of(error: Option<&str>) -> Outcome {
        let Some(text) = error else { return Outcome::Done };
        let why = shown(text, 120);
        if text.contains("didn't allow")
            || text.contains("declined")
            || text.contains("Nobody answered")
        {
            Outcome::Refused(why)
        } else {
            Outcome::Failed(why)
        }
    }
}

/// The element an action was on, as the page described it just before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub reference: String,
    /// Its accessible name: label, aria-label, text, placeholder…
    pub name: String,
    pub secret: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: usize,
    /// Seconds since 1970.
    pub at: f64,
    /// Who asked: "Claude Code in the tab “api”".
    pub asker: String,
    pub tool: String,
    /// What was done, masked.
    pub action: String,
    pub outcome: Outcome,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentActions {
    rows: Vec<Row>,
    dropped: usize,
    next: usize,
}

impl AgentActions {
    /// Oldest first.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn dropped(&self) -> usize {
        self.dropped
    }

    pub fn append(&mut self, tool: &str, action: &str, asker: &str, outcome: Outcome, at: f64) {
        self.next += 1;
        self.rows.push(Row {
            id: self.next,
            at,
            asker: asker.to_owned(),
            tool: tool.to_owned(),
            action: action.to_owned(),
            outcome,
        });
        if self.rows.len() > LIMIT {
            let over = self.rows.len() - LIMIT;
            self.rows.drain(..over);
            self.dropped += over;
        }
    }

    pub fn clear(&mut self) {
        self.rows.clear();
        self.dropped = 0;
    }

    /// The tab's lines: what was dropped first, then the rows oldest first,
    /// each at the time `clock` says.
    pub fn lines(&self, clock: impl Fn(f64) -> String) -> Vec<String> {
        let mut out = Vec::new();
        if self.dropped > 0 {
            let plural = if self.dropped == 1 { "" } else { "s" };
            out.push(format!(
                "({} older action{plural} dropped — the newest {LIMIT} are kept)",
                self.dropped
            ));
        }
        out.extend(self.rows.iter().map(|row| line(row, &clock(row.at))));
        out
    }
}

/// A row as one line: `12:03:04  click e3 “Save”  — done · Claude Code in the tab “api”`.
pub fn line(row: &Row, time: &str) -> String {
    let mut line = format!("{time}  {}  — {}", row.action, row.outcome.words());
    if let Some(reason) = row.outcome.reason() {
        line.push_str(&format!(": {reason}"));
    }
    format!("{line} · {}", row.asker)
}

/// What an agent reads of a text: credentials, token shapes and addresses'
/// passwords masked.
pub fn scrubbed(text: &str) -> String {
    let scrubbed = overterm_masking::scrub(text);
    let tokens = overterm_masking::tokens::mask_tokens(&scrubbed).0;
    overterm_masking::names::mask_urls(&tokens)
}

/// One line, cut and scrubbed: newlines and tabs as spaces.
pub fn shown(text: &str, limit: usize) -> String {
    let line: String = scrubbed(text)
        .chars()
        .map(|it| {
            if matches!(
                it,
                '\n' | '\r' | '\t' | '\u{2028}' | '\u{2029}' | '\u{85}' | '\u{b}' | '\u{c}'
            ) {
                ' '
            } else {
                it
            }
        })
        .collect();
    let line = line.trim_matches(|it: char| it == ' ' || it == '\t');
    let line = match line.char_indices().nth(limit) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line.to_owned(),
    };
    overterm_settings::visible::displayed(&line)
}

/// `e3 “Save”`, or the bare ref when the page didn't say.
pub fn element(reference: &str, target: Option<&Target>) -> String {
    let reference = if reference.is_empty() { "(no ref)".to_owned() } else { shown(reference, 24) };
    match target.filter(|it| !it.name.is_empty()) {
        Some(target) => format!("{reference} “{}”", shown(&target.name, 60)),
        None => reference,
    }
}

/// A typed text as the row shows it: masked whole when the field or its
/// name is a secret's, else scrubbed and cut.
pub fn typed(text: &str, into: Option<&Target>) -> String {
    if text.is_empty() {
        return "“”".to_owned();
    }
    if let Some(target) = into
        && (target.secret
            || is_secret_field(&target.name)
            || overterm_masking::names::is_secret(&target.name))
    {
        return HIDDEN.to_owned();
    }
    let scrubbed = scrubbed(text);
    // A token-shaped value scrubbed whole: said hidden rather than a mask's dots.
    if scrubbed == overterm_masking::MASK || scrubbed == overterm_masking::names::mask(text) {
        return HIDDEN.to_owned();
    }
    format!("“{}”", shown(text, TEXT_LENGTH))
}

/// What a call did, as its row says it: its arguments read for the words a
/// person knows, every text through [`shown`].
pub fn describe(tool: &str, arguments: &Map<String, Value>, target: Option<&Target>) -> String {
    let text = |key: &str| arguments.get(key).and_then(Value::as_str).unwrap_or_default();
    let whole = |key: &str| {
        arguments.get(key).and_then(Value::as_i64).map_or("?".to_owned(), |it| it.to_string())
    };
    let flag = |key: &str| arguments.get(key).and_then(Value::as_bool) == Some(true);
    let reference = text("ref");
    match tool {
        "browser_navigate" => format!("navigate {}", shown(text("url"), TEXT_LENGTH)),
        "browser_snapshot" => "read the page".to_owned(),
        "browser_click" => format!("click {}", element(reference, target)),
        "browser_type" => {
            let submit = if flag("submit") { ", then Enter" } else { "" };
            format!(
                "type into {}: {}{submit}",
                element(reference, target),
                typed(text("text"), target)
            )
        }
        "browser_screenshot" => "screenshot".to_owned(),
        "browser_console" if flag("errors_only") => "read the console's errors".to_owned(),
        "browser_console" => "read the console".to_owned(),
        "browser_network" if arguments.get("id").is_some_and(Value::is_i64) => {
            format!("read request #{}'s headers", whole("id"))
        }
        "browser_network" => "read the network log".to_owned(),
        "browser_network_request" => format!("read request #{}'s body", whole("id")),
        "browser_evaluate" => format!("evaluate {}", shown(text("script"), SCRIPT_LENGTH)),
        "browser_back" => "go back".to_owned(),
        "browser_reload" => "reload".to_owned(),
        "browser_tabs" => "list tabs".to_owned(),
        "browser_tab_new" => match text("url") {
            "" => "open a tab".to_owned(),
            url => format!("open a tab: {}", shown(url, TEXT_LENGTH)),
        },
        "browser_tab_select" => format!("switch to tab {}", whole("index")),
        "browser_tab_close" => format!("close tab {}", whole("index")),
        "browser_wait" => {
            let mut what = Vec::new();
            if !text("selector").is_empty() {
                what.push(format!("selector {}", shown(text("selector"), TEXT_LENGTH)));
            }
            if !text("text").is_empty() {
                what.push(format!("text “{}”", shown(text("text"), TEXT_LENGTH)));
            }
            if !text("url").is_empty() {
                what.push(format!("address {}", shown(text("url"), TEXT_LENGTH)));
            }
            if flag("load") {
                what.push("the load".to_owned());
            }
            if flag("network_idle") {
                what.push("an idle network".to_owned());
            }
            let gone = if flag("gone") { " to go" } else { "" };
            let what = if what.is_empty() { "nothing".to_owned() } else { what.join(", ") };
            format!("wait for {what}{gone}")
        }
        "browser_scroll" if !reference.is_empty() => {
            format!("scroll to {}", element(reference, target))
        }
        "browser_scroll" => {
            let mut keys: Vec<&String> = arguments.keys().filter(|it| *it != "ref").collect();
            keys.sort();
            let place: Vec<String> = keys
                .into_iter()
                .map(|key| {
                    let value = &arguments[key];
                    let value =
                        value.as_str().map_or_else(|| swift_described(value), ToOwned::to_owned);
                    format!("{key} {}", shown(&value, 20))
                })
                .collect();
            if place.is_empty() {
                "scroll".to_owned()
            } else {
                format!("scroll {}", place.join(", "))
            }
        }
        "browser_hover" => format!("hover over {}", element(reference, target)),
        "browser_press" => {
            let key = shown(text("key"), 30);
            if reference.is_empty() {
                format!("press {key}")
            } else {
                format!("press {key} in {}", element(reference, target))
            }
        }
        "browser_select" => {
            let values: Vec<String> = match arguments.get("values").and_then(Value::as_array) {
                Some(all) => all.iter().filter_map(Value::as_str).map(ToOwned::to_owned).collect(),
                None => arguments
                    .get("value")
                    .and_then(Value::as_str)
                    .map(|it| vec![it.to_owned()])
                    .unwrap_or_default(),
            };
            let said = if target.is_some_and(|it| it.secret) {
                HIDDEN.to_owned()
            } else {
                let quoted: Vec<String> =
                    values.iter().take(5).map(|it| format!("“{}”", shown(it, 40))).collect();
                quoted.join(", ")
            };
            format!("choose {said} in {}", element(reference, target))
        }
        "browser_dialog" => match arguments.get("accept").and_then(Value::as_bool) {
            None => "read the dialog".to_owned(),
            // A prompt's answer may be a password: never shown.
            Some(accept) => {
                format!("answer the dialog with {}", if accept { "OK" } else { "Cancel" })
            }
        },
        "browser_cookies" => "read cookies (names only)".to_owned(),
        "browser_storage" if flag("values") => "read stored values".to_owned(),
        "browser_storage" => "read stored keys".to_owned(),
        "browser_storage_set" => {
            let kind = if text("kind") == "session" { "sessionStorage" } else { "localStorage" };
            let key = shown(text("key"), 40);
            // The value is never shown: a stored value is often a token.
            if flag("remove") {
                format!("remove “{key}” from {kind}")
            } else {
                format!("set “{key}” in {kind}")
            }
        }
        _ => tool.strip_prefix("browser_").unwrap_or(tool).replace('_', " "),
    }
}

/// A value as Swift's string interpolation of `Any` says it: a number as a
/// number, a flag as `true`/`false`.
fn swift_described(value: &Value) -> String {
    match value {
        Value::Number(number) if number.is_f64() => {
            let it = number.as_f64().unwrap_or_default();
            if it.fract() == 0.0 && it.abs() < 1e16 { format!("{it:.1}") } else { it.to_string() }
        }
        Value::Bool(it) => it.to_string(),
        Value::Null => "<null>".to_owned(),
        other => other.to_string(),
    }
}

/// The element `ref` names — its name and whether it holds a secret — and,
/// with `ring`, a ring over it for `duration` ms (Swift's `markTarget`):
/// a fixed layer at the top of the document in a closed shadow root, so the
/// page's layout and events are untouched. Run in the agents' world.
pub const MARK_TARGET: &str = r#"const el = __ot.find(ref);
if (!el) return JSON.stringify({missing: true});
const secretWords = /pass(word|code|phrase)?\b|\bpwd|\botp\b|one.?time|\bcvc|\bcvv|card.?number|security.?code|\bpin\b|secret|token|api.?key/i;
const tag = el.tagName;
const isField = tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT';
let label = '';
if (isField && el.labels && el.labels.length) label = el.labels[0].innerText || '';
const name = (el.getAttribute('aria-label') || label || (isField ? '' : el.innerText) || el.placeholder || el.title
  || (isField ? '' : el.getAttribute('href')) || el.name || el.id || '').trim().replace(/\s+/g, ' ').slice(0, 80);
const auto = (el.getAttribute('autocomplete') || '').toLowerCase();
const said = [el.name, el.id, el.getAttribute('aria-label'), el.placeholder, label].filter(Boolean).join(' ');
const secret = el.type === 'password' || /password|one-time-code|cc-number|cc-csc|cc-exp/.test(auto) || secretWords.test(said);
let ringed = false;
if (ring) {
  for (const old of document.querySelectorAll('[data-overterm-agent-ring]')) old.remove();
  const host = document.createElement('div');
  host.setAttribute('data-overterm-agent-ring', '');
  host.setAttribute('aria-hidden', 'true');
  host.style.cssText = 'all:initial;position:fixed;left:0;top:0;width:0;height:0;overflow:visible;z-index:2147483647;pointer-events:none;';
  const root = host.attachShadow({mode: 'closed'});
  const box = document.createElement('div');
  box.style.cssText = 'position:fixed;pointer-events:none;box-sizing:border-box;border:2px solid #ff9f0a;border-radius:4px;'
    + 'box-shadow:0 0 0 3px rgba(255,159,10,0.35);opacity:1;transition:opacity 400ms ease-out;';
  root.appendChild(box);
  document.documentElement.appendChild(host);
  const place = () => {
    if (!el.isConnected) { box.style.display = 'none'; return; }
    const r = el.getBoundingClientRect();
    let x = r.left, y = r.top, w = __ot.view(el);
    for (let i = 0; i < 12 && w && w.frameElement; i++) {
      const f = w.frameElement, fr = f.getBoundingClientRect();
      x += fr.left + f.clientLeft; y += fr.top + f.clientTop;
      w = f.ownerDocument && f.ownerDocument.defaultView;
    }
    box.style.left = (x - 3) + 'px'; box.style.top = (y - 3) + 'px';
    box.style.width = (r.width + 6) + 'px'; box.style.height = (r.height + 6) + 'px';
  };
  let alive = true;
  const tick = () => { if (!alive) return; place(); requestAnimationFrame(tick); };
  place();
  requestAnimationFrame(tick);
  setTimeout(() => { box.style.opacity = '0'; }, Math.max(0, duration - 400));
  setTimeout(() => { alive = false; host.remove(); }, duration);
  ringed = true;
}
return JSON.stringify({name, secret, ringed});"#;
