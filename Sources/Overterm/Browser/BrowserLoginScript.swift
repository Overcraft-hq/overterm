import WebKit

/// The page script saved passwords use (R3), in a content world of its own:
/// the page's scripts can't see it, call it, nor post to its handler —
/// which is registered in that world only. It says when a frame has a
/// password field and what a submitted login typed; it never fills.
/// Filling is the app's: values handed straight to one frame's fields by
/// `fillScript`, run in that world and gone when it returns.
package enum BrowserLoginScript {
    @MainActor package static let world = WKContentWorld.world(name: "overterm-logins")
    package static let handler = "overtermLogin"

    /// Finding the fields, shared by both scripts.
    private static let fields = """
        const visible = (el) => {
          if (!el || el.disabled || el.readOnly) return false;
          const r = el.getBoundingClientRect();
          if (r.width < 2 || r.height < 2) return false;
          const s = getComputedStyle(el);
          return s.visibility !== 'hidden' && s.display !== 'none';
        };
        const passwords = (root) => Array.from((root || document).querySelectorAll('input[type=password]')).filter(visible);
        const auto = (el) => (el.getAttribute('autocomplete') || '').toLowerCase();
        const userFor = (pw) => {
          const scope = pw.form || document;
          const inputs = Array.from(scope.querySelectorAll('input')).filter(visible);
          const tagged = inputs.find(i => /\\b(username|email)\\b/.test(auto(i)));
          if (tagged) return tagged;
          for (let i = inputs.indexOf(pw) - 1; i >= 0; i--) {
            const t = (inputs[i].getAttribute('type') || 'text').toLowerCase();
            if (['text', 'email', 'tel'].includes(t)) return inputs[i];
          }
          return null;
        };
        """

    /// At document start in every frame; the app listens only to the main
    /// frame and frames of its own origin.
    static let source = """
        (() => {
          if (window.__overtermLogins) return;
          window.__overtermLogins = true;
          \(fields)
          const post = (m) => { try { window.webkit.messageHandlers.\(handler).postMessage(m); } catch (e) {} };
          let reported = null;
          const scan = () => {
            const has = passwords().length > 0;
            if (has !== reported) { reported = has; post({ kind: 'form', present: has }); }
          };
          let pending = false;
          const later = () => { if (pending) return; pending = true; setTimeout(() => { pending = false; scan(); }, 250); };
          // The field that holds the login's password: a new one on a
          // sign-up or change form, else the first filled.
          const sent = (root) => {
            const list = passwords(root).filter(p => p.value);
            const fresh = list.filter(p => auto(p) === 'new-password');
            const pw = fresh.length ? fresh[fresh.length - 1] : list[0];
            if (!pw) return;
            const user = userFor(pw);
            post({ kind: 'submit', username: user ? user.value : '', password: pw.value });
          };
          document.addEventListener('submit', (e) => sent(e.target), true);
          // A login sent by script, no form submitted: Enter in its
          // password field, or a click on a button that submits no form.
          document.addEventListener('keydown', (e) => {
            const t = e.target;
            if (e.key === 'Enter' && t && t.tagName === 'INPUT' && t.type === 'password' && !t.form) sent(document);
          }, true);
          document.addEventListener('click', (e) => {
            const b = e.target && e.target.closest ? e.target.closest('button, input[type=submit], [role=button]') : null;
            if (!b) return;
            const form = b.form || b.closest('form');
            if (form && (b.type || '').toLowerCase() === 'submit') return;
            // Inside a form, only a button that says it signs in: not a
            // show-password eye pressed halfway through typing.
            if (form && !/log ?in|sign ?in|continue|submit|next|giri/i.test(b.textContent || b.value || '')) return;
            sent(form || document);
          }, true);
          const start = () => { scan(); new MutationObserver(later).observe(document, { childList: true, subtree: true, attributes: true, attributeFilter: ['type', 'style', 'class', 'hidden'] }); };
          if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start); else start();
        })();
        """

    /// One login into one frame: its password field (the current
    /// password's where a form has two) and the name before it, each set
    /// as typing would and told so by input and change events — only in a
    /// document of `expectedOrigin` (`location.origin`). Answers whether it filled.
    static let fillScript = """
        \(fields)
        if (location.origin !== expectedOrigin) return false;
        const list = passwords();
        if (!list.length) return false;
        const pw = list.find(p => auto(p) === 'current-password') || list.find(p => auto(p) !== 'new-password') || list[0];
        const set = (el, v) => {
          const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
          el.focus();
          setter.call(el, v);
          el.dispatchEvent(new Event('input', { bubbles: true }));
          el.dispatchEvent(new Event('change', { bubbles: true }));
        };
        const user = userFor(pw);
        if (user && username) set(user, username);
        set(pw, password);
        return true;
        """

    @MainActor static func install(in controller: WKUserContentController, handler target: WKScriptMessageHandler) {
        controller.addUserScript(WKUserScript(source: source, injectionTime: .atDocumentStart, forMainFrameOnly: false, in: world))
        controller.add(target, contentWorld: world, name: handler)
    }

    @MainActor static func uninstall(from controller: WKUserContentController) {
        controller.removeScriptMessageHandler(forName: handler, contentWorld: world)
    }
}
