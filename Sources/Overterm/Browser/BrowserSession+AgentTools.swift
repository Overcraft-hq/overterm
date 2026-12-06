import AppKit
import WebKit

/// The world an agent's scripts run in (Stage 9): a world of the app's
/// own, so the page's script can't see them. On macOS 27 it is made with
/// `WKContentWorld.Configuration.allowAccessingClosedShadowRoots`, so the
/// snapshot and the refs reach into closed shadow roots too; before, open
/// ones only. `browser_evaluate` alone runs in the page's own world —
/// what the agent wants there is the page's globals.
@MainActor
package enum BrowserAgentWorld {
    package static let world: WKContentWorld = {
        if #available(macOS 27, *) {
            let configuration = WKContentWorld.Configuration()
            configuration.allowAccessingClosedShadowRoots = true
            return WKContentWorld(configuration: configuration)
        }
        return .world(name: "overterm-agent")
    }()

    /// Whether closed shadow roots are read on this macOS.
    package static var readsClosedShadowRoots: Bool {
        if #available(macOS 27, *) { return true }
        return false
    }
}

/// A page's JavaScript dialogs and an agent's scripts in flight (Stage 9).
/// A dialog pauses the page's script, so a script an agent's call is
/// waiting on — a click whose handler calls `confirm()` — would never
/// return: it ends at once, and the call reads the dialog instead
/// (`BrowserAgentTools.Dialog`), which `browser_dialog` answers. The
/// person answers the same dialog on the sheet when the page shows.
@MainActor
package final class BrowserAgentPage {
    struct OpenDialog {
        let id: Int
        let dialog: BrowserAgentTools.Dialog
        let complete: @MainActor (Bool, String?) -> Void
        var sheet: (window: NSWindow, alert: NSWindow)?
    }

    private(set) var dialogs: [OpenDialog] = []
    private var nextID = 0
    private var scripts: [UUID: CheckedContinuation<ScriptValue, Error>] = [:]

    /// A script's answer, carried across the continuation.
    struct ScriptValue: @unchecked Sendable { let value: Any? }

    package var pending: BrowserAgentTools.Dialog? { dialogs.first?.dialog }

    /// A dialog opened: every agent script waiting ends, told so.
    func open(_ dialog: BrowserAgentTools.Dialog, complete: @escaping @MainActor (Bool, String?) -> Void) -> Int {
        nextID += 1
        dialogs.append(OpenDialog(id: nextID, dialog: dialog, complete: complete))
        for id in Array(scripts.keys) { finish(id, .failure(BrowserError.script(dialog.blocking))) }
        return nextID
    }

    func attach(_ id: Int, window: NSWindow, alert: NSWindow) {
        guard let index = dialogs.firstIndex(where: { $0.id == id }) else { return }
        dialogs[index].sheet = (window, alert)
    }

    /// Answers dialog `id` once — by its sheet, an agent or the clock —,
    /// its sheet taken down if it is up.
    func answer(_ id: Int, accept: Bool, text: String?) {
        guard let index = dialogs.firstIndex(where: { $0.id == id }) else { return }
        let open = dialogs.remove(at: index)
        if let sheet = open.sheet { sheet.window.endSheet(sheet.alert, returnCode: accept ? .alertFirstButtonReturn : .alertSecondButtonReturn) }
        open.complete(accept, text)
    }

    /// The first open dialog answered; throws when none is.
    func answerFirst(accept: Bool, text: String?) throws {
        guard let first = dialogs.first else { throw BrowserError.script("No dialog is open on the page.") }
        answer(first.id, accept: accept, text: text)
    }

    /// The page closes: each dialog cancelled, each script ended.
    func closeAll() {
        while let open = dialogs.first { answer(open.id, accept: false, text: nil) }
        for id in Array(scripts.keys) { finish(id, .failure(CancellationError())) }
    }

    /// Script in `webView`, ended at once when a dialog is open or opens meanwhile.
    func run(_ webView: WKWebView, _ source: String, arguments: [String: Any], world: WKContentWorld) async throws -> Any? {
        if let open = dialogs.first { throw BrowserError.script(open.dialog.blocking) }
        let id = UUID()
        nonisolated(unsafe) let arguments = arguments
        let answer = try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<ScriptValue, Error>) in
            scripts[id] = continuation
            Task { @MainActor in
                do {
                    let value = try await webView.callAsyncJavaScript(source, arguments: arguments, in: nil, contentWorld: world)
                    self.finish(id, .success(ScriptValue(value: value)))
                } catch {
                    self.finish(id, .failure(error))
                }
            }
        }
        return answer.value
    }

    private func finish(_ id: UUID, _ result: Result<ScriptValue, Error>) {
        scripts.removeValue(forKey: id)?.resume(with: result)
    }
}

extension BrowserSession {
    // MARK: Dialogs

    /// A JavaScript dialog: on the browser's window as a sheet when the
    /// page shows; kept for the agent whose call opened it while the page
    /// is parked (cancelled after `BrowserAgentTools.dialogWait`); else,
    /// parked with no agent acting, answered at once as before.
    func presentDialog(_ dialog: BrowserAgentTools.Dialog, complete: @escaping @MainActor (Bool, String?) -> Void) {
        let id = agentPage.open(dialog, complete: complete)
        if let window = webView.window, !BrowserParking.shared.holds(webView) {
            let alert = NSAlert()
            alert.messageText = dialog.message
            if !dialog.host.isEmpty { alert.informativeText = "“\(dialog.host)” says" }
            var field: NSTextField?
            switch dialog.kind {
            case .alert:
                alert.addButton(withTitle: "OK")
            case .confirm, .prompt:
                alert.addButton(withTitle: "OK")
                alert.addButton(withTitle: "Cancel")
            }
            if dialog.kind == .prompt {
                let input = NSTextField(frame: NSRect(x: 0, y: 0, width: 260, height: 24))
                input.stringValue = dialog.defaultText ?? ""
                alert.accessoryView = input
                field = input
            }
            agentPage.attach(id, window: window, alert: alert.window)
            alert.beginSheetModal(for: window) { [weak self] response in
                self?.agentPage.answer(id, accept: response == .alertFirstButtonReturn, text: field?.stringValue)
            }
        } else if agentActing() {
            DispatchQueue.main.asyncAfter(deadline: .now() + BrowserAgentTools.dialogWait) { [weak self] in
                MainActor.assumeIsolated { self?.agentPage.answer(id, accept: false, text: nil) }
            }
        } else {
            agentPage.answer(id, accept: true, text: dialog.defaultText ?? "")
        }
    }

    package var pendingAgentDialog: BrowserAgentTools.Dialog? { agentPage.pending }

    package func answerAgentDialog(accept: Bool, text: String?) throws { try agentPage.answerFirst(accept: accept, text: text) }

    // MARK: Agents' scripts

    /// An agent's script in the agent world, with the deep helpers
    /// (`BrowserAgentScripts.prelude`) in front.
    func agentRun(_ source: String, _ arguments: [String: Any] = [:]) async throws -> Any? {
        try await agentPage.run(webView, BrowserAgentScripts.prelude + source, arguments: arguments, world: BrowserAgentWorld.world)
    }

    /// An agent's script whose answer is a JSON object.
    func agentObject(_ source: String, _ arguments: [String: Any] = [:]) async throws -> [String: Any] {
        guard let text = try await agentRun(source, arguments) as? String, let data = text.data(using: .utf8),
            let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else { throw BrowserError.script("The page didn't answer.") }
        return object
    }

    package func scroll(_ arguments: [String: Any]) async throws -> BrowserAgentTools.ScrollPlace {
        let answer = try await agentObject(BrowserAgentScripts.scroll, arguments)
        if answer["missing"] as? Bool == true { throw BrowserError.noElement(arguments["ref"] as? String ?? "") }
        func number(_ key: String) -> Double { (answer[key] as? NSNumber)?.doubleValue ?? 0 }
        return BrowserAgentTools.ScrollPlace(x: number("x"), y: number("y"), maxX: number("maxX"), maxY: number("maxY"))
    }

    package func hover(ref: String) async throws {
        guard try await agentRun(BrowserAgentScripts.hover, ["ref": ref]) as? String == "ok" else { throw BrowserError.noElement(ref) }
    }

    package func pressKey(_ key: BrowserAgentTools.Key, ref: String?) async throws -> String {
        var arguments = key.arguments
        arguments["ref"] = ref ?? ""
        let answer = try await agentObject(BrowserAgentScripts.pressKey, arguments)
        if answer["missing"] as? Bool == true { throw BrowserError.noElement(ref ?? "") }
        return answer["did"] as? String ?? ""
    }

    package func select(ref: String, values: [String]) async throws -> [String] {
        let answer = try await agentObject(BrowserAgentScripts.select, ["ref": ref, "values": values])
        if answer["missing"] as? Bool == true { throw BrowserError.noElement(ref) }
        if let role = answer["notSelect"] as? String {
            throw BrowserError.script("\(ref) is a \(role), not a <select>: click it to open it, then click the option.")
        }
        if answer["disabled"] as? Bool == true { throw BrowserError.script("\(ref) is disabled.") }
        if answer["single"] as? Bool == true { throw BrowserError.script("\(ref) takes one option, not several.") }
        if let unknown = answer["unknown"] as? [String] {
            let options = (answer["options"] as? [String] ?? []).map { "“\($0)”" }.joined(separator: ", ")
            throw BrowserError.script("No option " + unknown.map { "“\($0)”" }.joined(separator: ", ") + " in \(ref) (or it is disabled). Its options: \(options).")
        }
        return answer["chosen"] as? [String] ?? []
    }

    package func probe(selector: String?, text: String?) async throws -> BrowserAgentTools.Probe {
        let answer = try await agentObject(BrowserAgentScripts.probe, ["selector": selector ?? "", "text": text ?? ""])
        if let bad = answer["bad"] as? String { throw BrowserError.script("\(BrowserAgentTools.badSelector): \(bad)") }
        return BrowserAgentTools.Probe(selector: answer["selector"] as? Bool ?? false, text: answer["text"] as? Bool ?? false, url: answer["url"] as? String ?? "")
    }

    // MARK: Cookies and storage

    /// The cookies of this page's store that go with its address.
    func pageCookies() async -> [HTTPCookie] {
        guard let url = webView.url ?? url, url.host != nil else { return [] }
        let all = await webView.configuration.websiteDataStore.httpCookieStore.allCookies()
        return all.filter { BrowserAgentTools.cookie(Self.agentCookie($0), appliesTo: url) }
    }

    static func agentCookie(_ cookie: HTTPCookie) -> BrowserAgentTools.Cookie {
        BrowserAgentTools.Cookie(
            name: cookie.name, domain: cookie.domain, path: cookie.path, secure: cookie.isSecure, httpOnly: cookie.isHTTPOnly,
            sameSite: cookie.sameSitePolicy?.rawValue, expires: cookie.expiresDate)
    }

    package func storage(values: Bool) async throws -> [BrowserAgentTools.Storage] {
        let answer = try await agentObject(
            BrowserAgentScripts.storage, ["values": values, "limit": BrowserAgentTools.storageKeys, "valueLimit": 20_000])
        return BrowserAgentTools.StorageKind.allCases.map { kind in
            let part = answer[kind.rawValue] as? [String: Any] ?? [:]
            let items = (part["items"] as? [[Any]] ?? []).compactMap { item -> BrowserAgentTools.Storage.Item? in
                guard item.count == 3, let key = item[0] as? String else { return nil }
                return BrowserAgentTools.Storage.Item(key: key, value: item[1] as? String, length: (item[2] as? NSNumber)?.intValue ?? 0)
            }
            return BrowserAgentTools.Storage(kind: kind, items: items, count: (part["count"] as? NSNumber)?.intValue ?? items.count, error: part["error"] as? String)
        }
    }

    package func setStorage(_ kind: BrowserAgentTools.StorageKind, key: String, value: String?) async throws {
        let answer = try await agentObject(BrowserAgentScripts.setStorage, ["kind": kind.rawValue, "key": key, "value": value ?? "", "remove": value == nil])
        if let error = answer["error"] as? String { throw BrowserError.script("\(kind.name) couldn't be changed: \(error)") }
    }
}

/// Stage 9's scripts, run in `BrowserAgentWorld`: each starts with
/// `prelude`, the walk through open (on macOS 27, closed too) shadow roots
/// and same-origin frames. Input is the page's own events, dispatched by
/// script — never the system's: the page can tell them from a person's.
package enum BrowserAgentScripts {
    package static let prelude = #"""
        const __ot = (() => {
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
        })();

        """#

    package static let snapshot = #"""
        const roots = __ot.roots();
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
        outer: for (const root of roots) {
          for (const el of root.querySelectorAll(selector)) {
            if (el.type === 'hidden' || !__ot.visible(el)) continue;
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
            let options = null;
            if (tag === 'SELECT') {
              const label = o => (o.label || o.text || o.value || '').trim().slice(0, 60);
              options = Array.from(el.options).slice(0, 30).map(label);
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
            if (el.readOnly && tag !== 'SELECT') states.push('readonly');
            if (el.willValidate && el.validity && !el.validity.valid) states.push('invalid');
            if (el === focused) states.push('focused');
            const place = root === document ? '' : (root.host ? 'shadow' : 'frame');
            elements.push({ref, role, name, value, secret, states, options, place});
            if (elements.length >= 300) break outer;
          }
        }
        const text = __ot.texts().join('\n').replace(/\n{3,}/g, '\n\n').slice(0, 8000);
        return JSON.stringify({title: document.title, url: location.href, text, elements, shadows, frames, unread: unread.slice(0, 20), full: elements.length >= 300});
        """#

    package static let click = #"""
        const el = __ot.find(ref);
        if (!el) return 'missing';
        el.scrollIntoView({block: 'center'});
        if (el.focus) el.focus();
        el.click();
        return 'ok';
        """#

    /// Types `text` into a field (replacing what is there) the way a
    /// framework notices — its own value setter, then input and change.
    package static let type = #"""
        const el = __ot.find(ref);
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
        return 'ok';
        """#

    package static let hover = #"""
        const el = __ot.find(ref);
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
        return 'ok';
        """#

    package static let scroll = #"""
        const el = ref ? __ot.find(ref) : null;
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
        return JSON.stringify({x: target.scrollLeft, y: target.scrollTop, maxX: Math.max(0, target.scrollWidth - width), maxY: Math.max(0, target.scrollHeight - height)});
        """#

    package static let pressKey = #"""
        let target = ref ? __ot.find(ref) : __ot.active();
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
        return JSON.stringify({did});
        """#

    package static let select = #"""
        const el = __ot.find(ref);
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
        return JSON.stringify({chosen: picked.map(label)});
        """#

    package static let probe = #"""
        let shown = false;
        if (selector) {
          for (const root of __ot.roots()) {
            let found;
            try { found = root.querySelectorAll(selector); } catch (e) { return JSON.stringify({bad: String(e.message)}); }
            for (const el of found) { if (__ot.visible(el)) { shown = true; break; } }
            if (shown) break;
          }
        }
        const said = text ? __ot.texts().some(t => t.includes(text)) : false;
        return JSON.stringify({selector: shown, text: said, url: location.href});
        """#

    package static let storage = #"""
        const out = {};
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
        return JSON.stringify(out);
        """#

    package static let setStorage = #"""
        try {
          const s = kind === 'local' ? window.localStorage : window.sessionStorage;
          if (remove) s.removeItem(key); else s.setItem(key, value);
          return JSON.stringify({});
        } catch (e) { return JSON.stringify({error: String(e.message || e)}); }
        """#
}
