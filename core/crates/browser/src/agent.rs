//! What an agent's browser runs in a page and says of it (Swift's
//! `BrowserAgentScripts` and `BrowserSession.describe`): the scripts, word for
//! word, run in a world of the app's own that the page's scripts can't see;
//! the snapshot as the text an agent reads, a secret field's value masked
//! however the page answered. Held to Swift's (`Tests/Answers/browser`:
//! `snapshot-text`, `secret-field`).
//!
//! Each script is the body of an async function. Its arguments are given as
//! constants before it ([`script`]); Swift hands them to WebKit by name.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value};

/// The mask a secret field's value is given.
pub const SECRET_MASK: &str = "‹hidden›";
/// The most of the page's text a snapshot gives.
pub const SNAPSHOT_TEXT_LIMIT: usize = 8000;

pub const PRELUDE: &str = r#"const __ot = (() => {
  const roots = () => {
    const out = [];
    const visit = (root, depth) => {
      if (depth > 12 || out.length >= 200) return;
      out.push(root);
      const doc = root.ownerDocument || root;
      const walker = doc.createTreeWalker(root, NodeFilter.SHOW_ELEMENT);
      for (let el = walker.nextNode(); el; el = walker.nextNode()) {
        if (el.shadowRoot) visit(el.shadowRoot, depth + 1);
        if (el.tagName === 'IFRAME' || el.tagName === 'FRAME') {
          let inner = null;
          try { inner = el.contentDocument; } catch (e) {}
          if (inner && inner.documentElement) visit(inner, depth + 1);
        }
      }
    };
    visit(document, 0);
    return out;
  };
  const find = (ref) => {
    const safe = String(ref).replace(/["\\]/g, '');
    for (const root of roots()) {
      const el = root.querySelector('[data-overterm-ref="' + safe + '"]');
      if (el) return el;
    }
    return null;
  };
  const active = () => {
    let el = document.activeElement;
    for (let i = 0; i < 20 && el; i++) {
      if (el.shadowRoot && el.shadowRoot.activeElement) { el = el.shadowRoot.activeElement; continue; }
      if (el.tagName === 'IFRAME' || el.tagName === 'FRAME') {
        let doc = null;
        try { doc = el.contentDocument; } catch (e) {}
        if (doc && doc.activeElement && doc.activeElement !== doc.body) { el = doc.activeElement; continue; }
      }
      break;
    }
    return el;
  };
  const view = (el) => (el && el.ownerDocument && el.ownerDocument.defaultView) || window;
  const visible = (el) => {
    const r = el.getBoundingClientRect();
    const style = view(el).getComputedStyle(el);
    return r.width > 0 && r.height > 0 && style.visibility !== 'hidden' && style.display !== 'none';
  };
  const texts = () => {
    const parts = [];
    const all = () => parts.join('\n');
    for (const root of roots()) {
      let text = '';
      if (root === document) text = document.body ? document.body.innerText : '';
      else if (root.host) text = Array.from(root.children)
        .filter(c => !['STYLE', 'SCRIPT', 'TEMPLATE', 'LINK', 'META'].includes(c.tagName))
        .map(c => c.innerText || '').join('\n');
      else text = root.body ? root.body.innerText : '';
      text = text.trim();
      if (text && !all().includes(text)) parts.push(text);
    }
    return parts;
  };
  return {roots, find, active, view, visible, texts};
})();"#;

pub const SNAPSHOT: &str = r#"const roots = __ot.roots();
for (const root of roots) root.querySelectorAll('[data-overterm-ref]').forEach(e => e.removeAttribute('data-overterm-ref'));
const selector = 'a[href],button,input,select,textarea,summary,[role=button],[role=link],[role=checkbox],[role=radio],[role=switch],[role=tab],[role=menuitem],[role=menuitemcheckbox],[role=menuitemradio],[role=option],[role=combobox],[role=slider],[role=textbox],[role=searchbox],[role=treeitem],[aria-expanded],[onclick],[contenteditable=true],[contenteditable=""]';
const secretWords = /pass(word|code|phrase)?\b|\bpwd|\botp\b|one.?time|\bcvc|\bcvv|card.?number|security.?code|\bpin\b|secret|token|api.?key/i;
const focused = __ot.active();
const elements = [];
let n = 0, shadows = 0, frames = 0;
const unread = [];
for (const root of roots) {
  if (root.host) shadows++; else if (root !== document) frames++;
  for (const f of root.querySelectorAll('iframe,frame')) {
    let readable = false;
    try { readable = !!(f.contentDocument && f.contentDocument.documentElement); } catch (e) {}
    if (!readable) {
      let host = '';
      try { host = new URL(f.getAttribute('src') || '', location.href).host; } catch (e) {}
      unread.push(host || '(no address)');
    }
  }
}
let more = 0;
for (const root of roots) {
  for (const el of root.querySelectorAll(selector)) {
    if (el.type === 'hidden' || !__ot.visible(el)) continue;
    if (elements.length >= 300) { more++; continue; }
    const ref = 'e' + (++n);
    el.setAttribute('data-overterm-ref', ref);
    const tag = el.tagName;
    let role = el.getAttribute('role') || tag.toLowerCase();
    if (el.type && tag !== 'BUTTON' && tag !== 'SELECT') role += '[' + el.type + ']';
    const name = (el.getAttribute('aria-label') || el.innerText || el.placeholder || el.title || el.getAttribute('href') || el.name || '')
      .trim().replace(/\s+/g, ' ').slice(0, 80);
    // A password, a one-time code, a card: only whether it is filled.
    const auto = (el.getAttribute('autocomplete') || '').toLowerCase();
    const said = [el.name, el.id, el.getAttribute('aria-label'), el.placeholder].filter(Boolean).join(' ');
    const secret = el.type === 'password' || /password|one-time-code|cc-number|cc-csc|cc-exp/.test(auto) || secretWords.test(said);
    let raw = ('value' in el && tag !== 'BUTTON' && el.type !== 'submit' && el.type !== 'checkbox' && el.type !== 'radio') ? String(el.value) : '';
    let options = null, moreOptions = 0;
    if (tag === 'SELECT') {
      const label = o => (o.label || o.text || o.value || '').trim().replace(/\s+/g, ' ').slice(0, 40);
      const all = Array.from(el.options);
      if (!secret) { options = all.slice(0, 20).map(o => ({t: label(o), s: o.selected})); moreOptions = Math.max(0, all.length - 20); }
      raw = Array.from(el.selectedOptions).map(label).join(', ');
    }
    const value = secret ? (raw ? '‹hidden›' : '') : raw.slice(0, 80);
    const states = [];
    const aria = (k) => el.getAttribute('aria-' + k);
    if (el.disabled || aria('disabled') === 'true') states.push('disabled');
    if (el.type === 'checkbox' || el.type === 'radio') states.push(el.indeterminate ? 'mixed' : el.checked ? 'checked' : 'unchecked');
    else if (aria('checked') !== null) states.push(aria('checked') === 'true' ? 'checked' : aria('checked') === 'mixed' ? 'mixed' : 'unchecked');
    if (aria('expanded') !== null) states.push(aria('expanded') === 'true' ? 'expanded' : 'collapsed');
    else if (tag === 'SUMMARY' && el.parentElement && el.parentElement.tagName === 'DETAILS') states.push(el.parentElement.open ? 'expanded' : 'collapsed');
    if (aria('selected') === 'true') states.push('selected');
    if (aria('pressed') === 'true') states.push('pressed');
    if (el.required || aria('required') === 'true') states.push('required');
    if (el.readOnly && tag !== 'SELECT') states.push('read-only');
    if (el.willValidate && el.validity && !el.validity.valid) states.push('invalid');
    if (el === focused) states.push('focused');
    if (root !== document) states.push(root.host ? 'in a component' : 'in a frame');
    const entry = {ref, role, name, value, secret, states};
    if (options) { entry.options = options; entry.moreOptions = moreOptions; }
    elements.push(entry);
  }
}
const full = __ot.texts().join('\n').replace(/\n{3,}/g, '\n\n');
const textCut = full.length > 8000 ? full.length : 0;
return JSON.stringify({title: document.title, url: location.href, text: full.slice(0, 8000), textCut, elements, more, shadows, frames,
  unread: unread.length, unreadHosts: unread.slice(0, 20)});"#;

pub const CLICK: &str = r#"const el = __ot.find(ref);
if (!el) return 'missing';
el.scrollIntoView({block: 'center'});
if (el.focus) el.focus();
el.click();
return 'ok';"#;

pub const TYPE: &str = r#"const el = __ot.find(ref);
if (!el) return 'missing';
el.focus();
if (el.isContentEditable) {
  el.textContent = text;
} else {
  const proto = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype
    : el.tagName === 'SELECT' ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
  const setter = Object.getOwnPropertyDescriptor(proto, 'value');
  if (setter && setter.set) { setter.set.call(el, text); } else { el.value = text; }
}
el.dispatchEvent(new Event('input', {bubbles: true, composed: true}));
el.dispatchEvent(new Event('change', {bubbles: true}));
if (submit) {
  const enter = {key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true, composed: true};
  el.dispatchEvent(new KeyboardEvent('keydown', enter));
  el.dispatchEvent(new KeyboardEvent('keyup', enter));
  if (el.form) { el.form.requestSubmit ? el.form.requestSubmit() : el.form.submit(); }
}
return 'ok';"#;

pub const HOVER: &str = r#"const el = __ot.find(ref);
if (!el) return 'missing';
el.scrollIntoView({block: 'center', inline: 'center'});
const r = el.getBoundingClientRect();
const at = {clientX: r.left + r.width / 2, clientY: r.top + r.height / 2, composed: true, cancelable: true};
for (const [type, bubbles] of [['pointerover', true], ['pointerenter', false], ['mouseover', true], ['mouseenter', false], ['pointermove', true], ['mousemove', true]]) {
  const init = Object.assign({bubbles}, at);
  el.dispatchEvent(type.startsWith('pointer')
    ? new PointerEvent(type, Object.assign({pointerType: 'mouse', isPrimary: true}, init))
    : new MouseEvent(type, init));
}
return 'ok';"#;

/// `body` after its arguments and the walk every script starts with: what a
/// web view runs. Each argument is a constant of its name, its value JSON.
pub fn script(body: &str, arguments: &Map<String, Value>) -> String {
    let mut out = String::new();
    for (name, value) in arguments {
        // A name of ours, never the agent's: only letters.
        debug_assert!(name.chars().all(|it| it.is_ascii_alphabetic()), "{name}");
        // JSON is JavaScript, but for the two line ends it allows in strings.
        let value = value.to_string().replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029");
        out.push_str(&format!("const {name} = {value};\n"));
    }
    out.push_str(PRELUDE);
    out.push_str("\n\n");
    out.push_str(body);
    out
}

/// A field's name that says it holds a secret.
pub fn is_secret_field(name: &str) -> bool {
    static SECRET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)pass(word|code|phrase)?\b|\bpwd|\botp\b|one.?time|\bcvc|\bcvv|card.?number|security.?code|\bpin\b|secret|token|api.?key")
            .expect("a pattern")
    });
    SECRET.is_match(name)
}

/// A number as Foundation's `as? Int` takes one from JSON: a whole one.
fn whole(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    value.as_i64().or_else(|| {
        let it = value.as_f64()?;
        (it.fract() == 0.0 && it.abs() < 9.2e18).then_some(it as i64)
    })
}

/// A number as `NSNumber.intValue` reads one: cut toward zero, a flag as 0 or 1.
fn int_value(value: Option<&Value>) -> i64 {
    match value {
        Some(Value::Bool(it)) => i64::from(*it),
        Some(Value::Number(it)) => {
            it.as_i64().unwrap_or_else(|| it.as_f64().map_or(0, |it| it as i64))
        }
        _ => 0,
    }
}

fn text<'a>(object: &'a Map<String, Value>, key: &str) -> &'a str {
    object.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Every one a string, or none.
fn strings(value: Option<&Value>) -> Option<Vec<&str>> {
    value?.as_array()?.iter().map(Value::as_str).collect()
}

/// The snapshot script's answer as the text an agent reads. A field that
/// holds a secret — by its type, its `autocomplete` or its name — says only
/// whether it is filled: the script masks it, and this masks it again
/// whatever the page's own scripts did to that one.
pub fn describe(page: &Map<String, Value>) -> String {
    let mut out = format!("Page: {}\nURL: {}\n", text(page, "title"), text(page, "url"));
    let elements: Option<Vec<&Map<String, Value>>> = page
        .get("elements")
        .and_then(Value::as_array)
        .and_then(|it| it.iter().map(Value::as_object).collect());
    if let Some(elements) = elements.filter(|it| !it.is_empty()) {
        out.push_str("\nControls (use the ref):\n");
        for element in elements {
            let role = text(element, "role");
            let name = text(element, "name");
            let mut line = format!("- [{}] {role} “{name}”", text(element, "ref"));
            let secret = element.get("secret") == Some(&Value::Bool(true))
                || role.contains("[password]")
                || is_secret_field(name);
            if let Some(value) =
                element.get("value").and_then(Value::as_str).filter(|it| !it.is_empty())
            {
                line.push_str(&format!(" value=“{}”", if secret { SECRET_MASK } else { value }));
            }
            if let Some(states) = strings(element.get("states")).filter(|it| !it.is_empty()) {
                line.push_str(&format!(" ({})", states.join(", ")));
            }
            let options: Option<Vec<&Map<String, Value>>> = element
                .get("options")
                .and_then(Value::as_array)
                .and_then(|it| it.iter().map(Value::as_object).collect());
            if !secret && let Some(options) = options.filter(|it| !it.is_empty()) {
                let said: Vec<String> = options
                    .iter()
                    .map(|option| {
                        let text = text(option, "t");
                        if option.get("s") == Some(&Value::Bool(true)) {
                            format!("“{text}” (selected)")
                        } else {
                            format!("“{text}”")
                        }
                    })
                    .collect();
                line.push_str(&format!(" options: {}", said.join(", ")));
                if let Some(more) = whole(element.get("moreOptions")).filter(|it| *it > 0) {
                    line.push_str(&format!(" and {more} more"));
                }
            }
            out.push_str(&line);
            out.push('\n');
        }
    }
    if let Some(more) = whole(page.get("more")).filter(|it| *it > 0) {
        out.push_str(&format!("({more} more controls not listed)\n"));
    }
    if let Some(unread) = whole(page.get("unread")).filter(|it| *it > 0) {
        let hosts = strings(page.get("unreadHosts")).unwrap_or_default();
        let hosts =
            if hosts.is_empty() { String::new() } else { format!(": {}", hosts.join(", ")) };
        out.push_str(&format!("({unread} frames from other sites not read{hosts})\n"));
    }
    let shadows = int_value(page.get("shadows"));
    let frames = int_value(page.get("frames"));
    if shadows > 0 || frames > 0 {
        let s = |n: i64| if n == 1 { "" } else { "s" };
        out.push_str(&format!(
            "(read through {shadows} shadow root{} and {frames} same-origin frame{})\n",
            s(shadows),
            s(frames)
        ));
    }
    out.push_str(&format!("\nText:\n{}", text(page, "text")));
    if let Some(total) = whole(page.get("textCut")).filter(|it| *it > 0) {
        out.push_str(&format!("\n(text cut at {SNAPSHOT_TEXT_LIMIT} of {total} characters)"));
    }
    out
}
