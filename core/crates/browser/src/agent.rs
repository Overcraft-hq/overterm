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
use serde_json::{Map, Value, json};
use unicode_segmentation::UnicodeSegmentation as _;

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

pub const SCROLL: &str = r#"const el = ref ? __ot.find(ref) : null;
if (ref && !el) return JSON.stringify({missing: true});
if (el && !direction && !to) el.scrollIntoView({block: 'center', inline: 'nearest', behavior: 'instant'});
const doc = el ? el.ownerDocument : document;
const pageScroller = doc.scrollingElement || doc.documentElement;
const target = el && (direction || to) ? el : pageScroller;
const view = __ot.view(target);
const isPage = target === pageScroller;
const height = isPage ? view.innerHeight : target.clientHeight;
const width = isPage ? view.innerWidth : target.clientWidth;
if (to === 'top') target.scrollTo({top: 0, behavior: 'instant'});
else if (to === 'bottom') target.scrollTo({top: target.scrollHeight, behavior: 'instant'});
else if (to === 'left') target.scrollTo({left: 0, behavior: 'instant'});
else if (to === 'right') target.scrollTo({left: target.scrollWidth, behavior: 'instant'});
if (direction) {
  const vertical = direction === 'up' || direction === 'down';
  const d = amount > 0 ? amount : Math.round((vertical ? height : width) * 0.8);
  target.scrollBy({left: direction === 'left' ? -d : direction === 'right' ? d : 0, top: direction === 'up' ? -d : direction === 'down' ? d : 0, behavior: 'instant'});
}
return JSON.stringify({x: target.scrollLeft, y: target.scrollTop, maxX: Math.max(0, target.scrollWidth - width), maxY: Math.max(0, target.scrollHeight - height)});"#;

pub const PRESS_KEY: &str = r#"let target = ref ? __ot.find(ref) : __ot.active();
if (ref && !target) return JSON.stringify({missing: true});
if (ref && target.focus) target.focus();
if (!target || target === document.documentElement) target = document.body || document.documentElement;
const init = {key, code, keyCode, which: keyCode, ctrlKey: ctrl, shiftKey: shift, altKey: alt, metaKey: meta, bubbles: true, cancelable: true, composed: true};
const doc = target.ownerDocument || document;
const textField = (t) => !t.readOnly && !t.disabled && (t.tagName === 'TEXTAREA' || (t.tagName === 'INPUT'
  && ['text', 'search', 'email', 'url', 'tel', 'password', 'number', ''].includes((t.getAttribute('type') || '').toLowerCase())));
const setValue = (t, value) => {
  const proto = t.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  Object.getOwnPropertyDescriptor(proto, 'value').set.call(t, value);
};
const insert = (t, s) => {
  try {
    if (t.selectionStart === null) throw 0;
    t.setRangeText(s, t.selectionStart, t.selectionEnd, 'end');
  } catch (e) { setValue(t, t.value + s); }
  t.dispatchEvent(new InputEvent('input', {bubbles: true, composed: true, inputType: 'insertText', data: s}));
};
let did = '';
const down = target.dispatchEvent(new KeyboardEvent('keydown', init));
if (!down) did = 'the page took it';
else {
  if (printable || key === 'Enter') target.dispatchEvent(new KeyboardEvent('keypress', Object.assign({charCode: key === 'Enter' ? 13 : key.charCodeAt(0)}, init)));
  if (printable && textField(target)) { insert(target, key); did = 'typed'; }
  else if (printable && target.isContentEditable) { doc.execCommand('insertText', false, key); did = 'typed'; }
  else if (key === 'Backspace' && textField(target)) {
    try {
      let s = target.selectionStart, e = target.selectionEnd;
      if (s === null) throw 0;
      if (s === e && s > 0) s--;
      target.setRangeText('', s, e, 'end');
    } catch (x) { setValue(target, target.value.slice(0, -1)); }
    target.dispatchEvent(new InputEvent('input', {bubbles: true, composed: true, inputType: 'deleteContentBackward'}));
    did = 'deleted';
  } else if (key === 'Enter') {
    if (target.tagName === 'TEXTAREA') { insert(target, '\n'); did = 'new line'; }
    else if (target.tagName === 'INPUT' && target.form) { target.form.requestSubmit ? target.form.requestSubmit() : target.form.submit(); did = 'submitted'; }
    else if (['BUTTON', 'A', 'SUMMARY'].includes(target.tagName) || target.getAttribute('role') === 'button') { target.click(); did = 'clicked'; }
  } else if (key === ' ' && (['BUTTON', 'SUMMARY'].includes(target.tagName) || ['checkbox', 'radio'].includes(target.type) || target.getAttribute('role') === 'button')) {
    target.click(); did = 'clicked';
  } else if (key === 'Tab') {
    const all = Array.from(doc.querySelectorAll('a[href],button,input,select,textarea,summary,[tabindex],[contenteditable=true]'))
      .filter(e => e.tabIndex >= 0 && !e.disabled && e.type !== 'hidden' && __ot.visible(e));
    if (all.length) {
      const at = all.indexOf(target);
      const next = shift ? (at <= 0 ? all.length - 1 : at - 1) : (at + 1) % all.length;
      all[next].focus();
      did = 'focus moved';
    }
  }
}
target.dispatchEvent(new KeyboardEvent('keyup', init));
return JSON.stringify({did});"#;

pub const SELECT: &str = r#"const el = __ot.find(ref);
if (!el) return JSON.stringify({missing: true});
if (el.tagName !== 'SELECT') return JSON.stringify({notSelect: el.getAttribute('role') || el.tagName.toLowerCase()});
if (el.disabled) return JSON.stringify({disabled: true});
const options = Array.from(el.options);
const label = o => (o.label || o.text || '').trim();
const picked = [], unknown = [];
for (const v of values) {
  const o = options.find(o => o.value === v) || options.find(o => label(o) === v) || options.find(o => label(o).toLowerCase() === String(v).toLowerCase());
  if (o && !o.disabled) picked.push(o); else unknown.push(v);
}
if (unknown.length) return JSON.stringify({unknown, options: options.slice(0, 30).map(label)});
if (!el.multiple && picked.length > 1) return JSON.stringify({single: true});
el.focus();
for (const o of options) o.selected = picked.includes(o);
el.dispatchEvent(new Event('input', {bubbles: true, composed: true}));
el.dispatchEvent(new Event('change', {bubbles: true}));
return JSON.stringify({chosen: picked.map(label)});"#;

pub const PROBE: &str = r#"let shown = false;
if (selector) {
  for (const root of __ot.roots()) {
    let found;
    try { found = root.querySelectorAll(selector); } catch (e) { return JSON.stringify({bad: String(e.message)}); }
    for (const el of found) { if (__ot.visible(el)) { shown = true; break; } }
    if (shown) break;
  }
}
const said = text ? __ot.texts().some(t => t.includes(text)) : false;
return JSON.stringify({selector: shown, text: said, url: location.href});"#;

/// A page's localStorage and sessionStorage: keys, sizes and, with
/// `values`, the values (Swift's `BrowserAgentScripts.storage`).
pub const STORAGE: &str = r#"const out = {};
for (const [name, get] of [['local', () => window.localStorage], ['session', () => window.sessionStorage]]) {
  try {
    const s = get();
    const items = [];
    for (let i = 0; i < s.length && i < limit; i++) {
      const k = s.key(i);
      const v = s.getItem(k) || '';
      items.push([k, values ? v.slice(0, valueLimit) : null, v.length]);
    }
    out[name] = {items, count: s.length};
  } catch (e) { out[name] = {items: [], count: 0, error: String(e.message || e)}; }
}
return JSON.stringify(out);"#;

/// A key set or removed (Swift's `BrowserAgentScripts.setStorage`).
pub const SET_STORAGE: &str = r#"try {
  const s = kind === 'local' ? window.localStorage : window.sessionStorage;
  if (remove) s.removeItem(key); else s.setItem(key, value);
  return JSON.stringify({});
} catch (e) { return JSON.stringify({error: String(e.message || e)}); }"#;

/// `browser_evaluate`'s body, run in the page's own world with `source`
/// given: its value as text, JSON for objects (Swift's `evaluate`).
pub const EVALUATE: &str = r#"const value = await (async () => { return eval(source); })();
if (value === undefined) return 'undefined';
if (typeof value === 'string') return value;
try { return JSON.stringify(value, null, 2); } catch (e) { return String(value); }"#;

/// The storages a [`STORAGE`] answer holds (Swift's `storages(from:)`).
pub fn storages(answer: &Map<String, Value>) -> Vec<crate::agent_data::Storage> {
    use crate::agent_data::{Storage, StorageItem, StorageKind};
    [StorageKind::Local, StorageKind::Session]
        .into_iter()
        .map(|kind| {
            let part = answer.get(kind.word()).and_then(Value::as_object);
            let field = |name: &str| part.and_then(|it| it.get(name));
            let items: Vec<StorageItem> = field("items")
                .and_then(Value::as_array)
                .map(|all| {
                    all.iter()
                        .filter_map(|item| {
                            let item = item.as_array().filter(|it| it.len() == 3)?;
                            Some(StorageItem {
                                key: item[0].as_str()?.to_owned(),
                                value: item[1].as_str().map(ToOwned::to_owned),
                                length: item[2].as_u64().unwrap_or(0) as usize,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let count =
                field("count").and_then(Value::as_u64).map_or(items.len(), |it| it as usize);
            let error = field("error").and_then(Value::as_str).map(ToOwned::to_owned);
            Storage { kind, items, count, error }
        })
        .collect()
}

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

/// `browser_wait`'s timeout, in seconds, when none is given, and the most.
pub const DEFAULT_WAIT: f64 = 10.0;
pub const MAX_WAIT: f64 = 30.0;

/// A wait's timeout as given, bounded.
pub fn wait_timeout(given: Option<&Value>) -> f64 {
    let seconds = given.and_then(Value::as_f64).unwrap_or(DEFAULT_WAIT);
    seconds.clamp(0.1, MAX_WAIT)
}

/// A number as Foundation writes it in JSON: a whole one without a point.
pub fn json_number(it: f64) -> Value {
    if it.fract() == 0.0 && it.abs() < 9.0e15 { json!(it as i64) } else { json!(it) }
}

/// A key as the page's KeyboardEvent says it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Key {
    pub key: String,
    pub code: String,
    pub key_code: u32,
    pub control: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
}

/// What a person sees as one character: Swift's `Character`.
fn characters(text: &str) -> usize {
    text.graphemes(true).count()
}

impl Key {
    /// A character typed into a field: one character, no Control or Meta.
    pub fn is_printable(&self) -> bool {
        characters(&self.key) == 1 && !self.control && !self.meta
    }

    /// What the press script is given.
    pub fn arguments(&self) -> Map<String, Value> {
        let mut out = Map::new();
        out.insert("key".into(), json!(self.key));
        out.insert("code".into(), json!(self.code));
        out.insert("keyCode".into(), json!(self.key_code));
        out.insert("ctrl".into(), json!(self.control));
        out.insert("shift".into(), json!(self.shift));
        out.insert("alt".into(), json!(self.alt));
        out.insert("meta".into(), json!(self.meta));
        out.insert("printable".into(), json!(self.is_printable()));
        out
    }
}

fn named(name: &str) -> Option<(&'static str, &'static str, u32)> {
    Some(match name {
        "enter" | "return" => ("Enter", "Enter", 13),
        "tab" => ("Tab", "Tab", 9),
        "escape" | "esc" => ("Escape", "Escape", 27),
        "backspace" => ("Backspace", "Backspace", 8),
        "delete" => ("Delete", "Delete", 46),
        "space" | "spacebar" => (" ", "Space", 32),
        "arrowup" | "up" => ("ArrowUp", "ArrowUp", 38),
        "arrowdown" | "down" => ("ArrowDown", "ArrowDown", 40),
        "arrowleft" | "left" => ("ArrowLeft", "ArrowLeft", 37),
        "arrowright" | "right" => ("ArrowRight", "ArrowRight", 39),
        "home" => ("Home", "Home", 36),
        "end" => ("End", "End", 35),
        "pageup" => ("PageUp", "PageUp", 33),
        "pagedown" => ("PageDown", "PageDown", 34),
        "insert" => ("Insert", "Insert", 45),
        _ => return None,
    })
}

/// `Enter`, `a`, `Control+a`, `Shift+Tab`, `Meta+Shift+K`, `F5`, `+`: none
/// for what isn't one key.
pub fn key(text: &str) -> Option<Key> {
    // Foundation's `.whitespaces`: spaces and tabs, not line ends.
    let trimmed = text.trim_matches(|it: char| {
        it == '\t'
            || (it.is_whitespace()
                && !matches!(
                    it,
                    '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
                ))
    });
    if trimmed.is_empty() || characters(trimmed) > 40 {
        return None;
    }
    let mut parts: Vec<&str> =
        if trimmed == "+" { vec!["+"] } else { trimmed.split('+').collect() };
    // "Control++": the last key is the plus.
    if let Some(held) = trimmed.strip_suffix("++") {
        parts = held.split('+').collect();
        parts.push("+");
    }
    let last = parts.pop().filter(|it| !it.is_empty())?;
    let mut made = Key::default();
    for modifier in parts {
        match modifier.to_lowercase().as_str() {
            "control" | "ctrl" => made.control = true,
            "shift" => made.shift = true,
            "alt" | "option" | "opt" => made.alt = true,
            "meta" | "cmd" | "command" | "super" => made.meta = true,
            _ => return None,
        }
    }
    let count = characters(last);
    let lowered = last.to_lowercase();
    if let Some((key, code, key_code)) = named(&lowered) {
        (made.key, made.code, made.key_code) = (key.into(), code.into(), key_code);
    } else if (2..=3).contains(&count)
        && lowered.starts_with('f')
        && let Some(number) = swift_int(&last[1..]).filter(|it| (1..=12).contains(it))
    {
        made.key = format!("F{number}");
        made.code = made.key.clone();
        made.key_code = 111 + number as u32;
    } else if count == 1 {
        let scalar = last.chars().next()?;
        let upper = last.to_uppercase();
        if scalar.is_ascii_alphabetic() {
            made.key = if made.shift { upper.clone() } else { last.to_owned() };
            made.code = format!("Key{upper}");
            made.key_code = upper.chars().next().map_or(0, u32::from);
        } else if scalar.is_ascii_digit() {
            made.key = last.to_owned();
            made.code = format!("Digit{last}");
            made.key_code = u32::from(scalar);
        } else {
            made.key = last.to_owned();
        }
    } else {
        return None;
    }
    Some(made)
}

/// `Int(String)`: digits with a sign in front at most.
fn swift_int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|it| it.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// Where a page or an element is scrolled, as the script read it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollPlace {
    pub x: f64,
    pub y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

impl ScrollPlace {
    pub fn described(&self) -> String {
        let int = |it: f64| it.trunc() as i64;
        let mut out = format!("Scrolled to y={} of {}", int(self.y), int(self.max_y));
        if self.max_x > 0.0 {
            out.push_str(&format!(", x={} of {}", int(self.x), int(self.max_x)));
        }
        if self.max_y > 0.0 && self.y >= self.max_y - 1.0 {
            out.push_str(" (the bottom)");
        } else if self.y <= 0.0 {
            out.push_str(" (the top)");
        }
        out + "."
    }
}

/// `browser_scroll`'s arguments, checked: a direction or an edge, or a ref
/// alone. What the scroll script is given, or what the agent is told.
pub fn scroll_arguments(arguments: &Map<String, Value>) -> Result<Map<String, Value>, String> {
    let text = |name: &str| arguments.get(name).and_then(Value::as_str);
    let (element, direction, to) = (text("ref"), text("direction"), text("to"));
    if direction.is_some_and(|it| !["up", "down", "left", "right"].contains(&it)) {
        return Err("browser_scroll's direction is up, down, left or right.".into());
    }
    if to.is_some_and(|it| !["top", "bottom", "left", "right"].contains(&it)) {
        return Err("browser_scroll's to is top, bottom, left or right.".into());
    }
    if direction.is_none() && to.is_none() && element.is_none_or(str::is_empty) {
        return Err(
            "browser_scroll needs a direction, a “to” edge, or a ref to scroll into view.".into()
        );
    }
    let amount = arguments.get("amount").and_then(Value::as_f64);
    let mut out = Map::new();
    out.insert("ref".into(), json!(element.unwrap_or_default()));
    out.insert("direction".into(), json!(direction.unwrap_or_default()));
    out.insert("to".into(), json!(to.unwrap_or_default()));
    out.insert("amount".into(), json_number(amount.map_or(0.0, |it| it.clamp(1.0, 100_000.0))));
    Ok(out)
}
