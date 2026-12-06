import AppKit
import WebKit

/// An element of the page, picked for Ask an Agent About This Element…
/// (Stage 8 (d) of docs/design/browser/analysis.md): the one a right-click
/// was on, remembered by a script in a world of Overterm's own (the page's
/// scripts can't see or change it), or one named by a selector — the hook
/// the Web Inspector's selection uses once the inspector is first-class
/// (Stage 1). Read once, when asked: its selector, tag, text, HTML and box.
package enum BrowserElementPick {
    /// The world the scripts run in: the page's DOM, none of its globals.
    package static var world: WKContentWorld { WKContentWorld.world(name: "overterm-element") }

    /// Remembers what each right-click was on, before WebKit's menu opens.
    package static let trackScript = """
        (function () {
          if (window.__overtermPick) return;
          window.__overtermPick = true;
          document.addEventListener('contextmenu', e => {
            const path = e.composedPath ? e.composedPath() : [];
            window.__overtermTarget = path.length ? path[0] : e.target;
          }, true);
        })();
        """

    /// The element — `selector`'s, else the right-click's — as JSON, or null.
    package static let describeScript = """
        let el = selector ? document.querySelector(selector) : window.__overtermTarget;
        if (el && el.nodeType !== 1) el = el.parentElement;
        if (!el || !el.isConnected) return null;
        const unique = id => { try { return document.querySelectorAll('#' + CSS.escape(id)).length === 1; } catch (e) { return false; } };
        const parts = [];
        for (let n = el; n && n.nodeType === 1 && n !== document.documentElement; n = n.parentElement) {
          if (n.id && unique(n.id)) { parts.unshift('#' + CSS.escape(n.id)); break; }
          let part = n.localName + Array.from(n.classList).slice(0, 2).map(c => '.' + CSS.escape(c)).join('');
          const parent = n.parentElement;
          if (parent) {
            const same = Array.from(parent.children).filter(c => c.localName === n.localName);
            if (same.length > 1) part += ':nth-of-type(' + (same.indexOf(n) + 1) + ')';
          }
          parts.unshift(part);
          if (parts.length >= 10) break;
        }
        const r = el.getBoundingClientRect();
        const text = String(el.innerText || el.textContent || '').slice(0, 4000);
        const html = String(el.outerHTML || '').slice(0, 40000);
        return JSON.stringify({selector: parts.join(' > '), tag: el.localName, text, html, x: r.x, y: r.y, width: r.width, height: r.height});
        """

    /// `png` (a picture of the whole viewport, `viewport` wide in CSS
    /// pixels) cut to `box` and a margin around it; nil when the box is off
    /// the picture.
    package static func crop(_ png: Data, to box: CGRect, viewport: CGSize, margin: CGFloat = 8) -> Data? {
        guard viewport.width > 0, let bitmap = NSBitmapImageRep(data: png), let image = bitmap.cgImage else { return nil }
        let scale = CGFloat(image.width) / viewport.width
        let wanted = box.insetBy(dx: -margin, dy: -margin)
        let pixels = CGRect(x: wanted.minX * scale, y: wanted.minY * scale, width: wanted.width * scale, height: wanted.height * scale)
            .intersection(CGRect(x: 0, y: 0, width: image.width, height: image.height)).integral
        guard !pixels.isNull, pixels.width >= 1, pixels.height >= 1, let cut = image.cropping(to: pixels) else { return nil }
        return NSBitmapImageRep(cgImage: cut).representation(using: .png, properties: [:])
    }
}

/// The page's view: WebKit's own, with Ask an Agent About This Element…
/// at the end of its right-click menu.
@MainActor
package final class BrowserWebView: WKWebView {
    package var onAskAboutElement: (() -> Void)?

    package static let askItemID = "browserAskAboutElement"

    package override func willOpenMenu(_ menu: NSMenu, with event: NSEvent) {
        super.willOpenMenu(menu, with: event)
        guard onAskAboutElement != nil, !menu.items.contains(where: { $0.identifier?.rawValue == Self.askItemID }) else { return }
        if !menu.items.isEmpty { menu.addItem(.separator()) }
        menu.addItem(askItem())
    }

    /// The menu's item — the scenario's too.
    package func askItem() -> NSMenuItem {
        let item = NSMenuItem(title: "Ask an Agent About This Element…", action: #selector(askAboutElement), keyEquivalent: "")
        item.target = self
        item.image = NSImage(systemSymbolName: "sparkles", accessibilityDescription: nil)
        item.identifier = NSUserInterfaceItemIdentifier(Self.askItemID)
        return item
    }

    @objc private func askAboutElement() { onAskAboutElement?() }
}
