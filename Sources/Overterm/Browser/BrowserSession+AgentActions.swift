import Foundation

/// What agents did on a page (BROW-N5): its rows, and the ring over the
/// element an agent clicks or types into.
extension BrowserSession: BrowserAgentActionLog {
    package func recordAgentAction(tool: String, action: String, asker: String, outcome: BrowserAgentActions.Outcome, permission: String?) {
        agentActions.append(tool: tool, action: action, asker: asker, outcome: outcome, permission: permission)
    }

    /// The Agent tab's Clear.
    package func clearAgentActions() { agentActions.clear() }

    /// The element `ref` names, as the row says it — its accessible name,
    /// whether it is a secret field — read in the agent's world just before
    /// the action; with `ring`, a ring drawn over it for
    /// `BrowserAgentActions.ringDuration`. Nil when the page didn't answer:
    /// the row then says the ref alone, and the action goes on regardless.
    package func markAgentTarget(ref: String, ring: Bool) async -> BrowserAgentActions.Target? {
        guard webView.url != nil, !isSuspended, dialogs.isEmpty else { return nil }
        let duration = Int(BrowserAgentActions.ringDuration * 1000)
        guard let answer = try? await agentObject(BrowserAgentScripts.markTarget, ["ref": ref, "ring": ring, "duration": duration]),
            answer["missing"] as? Bool != true
        else { return nil }
        if answer["ringed"] as? Bool == true { agentRingsDrawn += 1 }
        return BrowserAgentActions.Target(ref: ref, name: answer["name"] as? String ?? "", secret: answer["secret"] as? Bool ?? false)
    }
}

extension BrowserAgentScripts {
    /// Reads the element `ref` names — its name as the snapshot gives it,
    /// a field's label first, and whether it holds a secret — and, with
    /// `ring`, draws a ring over it: a fixed layer at the top of the
    /// document, `pointer-events: none`, its box in a closed shadow root,
    /// so the page's layout and events are untouched; it follows the
    /// element (a scroll, a frame) until it fades, then is removed. Runs
    /// in `BrowserAgentWorld`, the app's own world: the page's script sees
    /// none of it but the layer's node, which says it is Overterm's.
    package static let markTarget = #"""
        const el = __ot.find(ref);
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
        return JSON.stringify({name, secret, ringed});
        """#
}
