import AppKit
import WebKit

/// A browser screenshot with what looks secret boxed out: opaque boxes —
/// never a blur, which can be undone — drawn in Swift over the captured
/// picture. The page itself is never changed.
///
/// Its order (`BrowserSession.screenshot(masking:)`): the sensitive places
/// are read first, by a script in a content world of its own (`world`: the
/// page's scripts can't see it, nor change what it finds), then the
/// snapshot is taken, then the boxes are drawn. When the places can't be
/// read, no picture leaves — never one unmasked in its stead.
///
/// What is hidden, in the viewport's coordinates scaled to the picture:
/// - **fields**: `input[type=password]`; an `autocomplete` of
///   `current-password`, `new-password`, `one-time-code` or `cc-*`; a field
///   whose name or id `Secrets.isSecret`/`namesPassword` finds, or whose
///   label says password, token, PIN, API key… (`labelWords`); a field
///   whose value holds a token or one of the values below;
/// - **text**: token shapes (`Secrets.tokenShapes`: JWTs, GitHub's, `sk-`,
///   AWS keys, Slack's, private keys) and the tab's environment's secret
///   values (`Secrets.values(in:)`), each match's own rectangles (a DOM
///   Range's), not its element's.
///
/// Every picture says how many regions were hidden and never that it is
/// complete: a cross-origin frame can't be read (counted, said), nor a
/// closed shadow root, a canvas or an image's pixels.
package enum ScreenshotMask {
    /// The boxes' colour: opaque, the same on every page.
    package static let boxColor = CGColor(srgbRed: 0.10, green: 0.10, blue: 0.11, alpha: 1)
    /// CSS pixels added around each region.
    package static let padding: CGFloat = 2

    /// The world the scripts run in: none of the page's.
    @MainActor package static let world = WKContentWorld.world(name: "OvertermScreenshotMask")

    // MARK: What the page holds (the script's answer)

    /// A form field on screen.
    package struct Field: Decodable, Equatable {
        /// Its rectangle in the top viewport, CSS pixels: x, y, width, height.
        package var r: [Double]
        package var type: String = ""
        /// Its `autocomplete`.
        package var ac: String = ""
        package var name: String = ""
        package var id: String = ""
        /// Its labels', `aria-label`'s and placeholder's words.
        package var label: String = ""
        /// What it shows; never read of a password field.
        package var value: String?

        package init(r: [Double], type: String = "", ac: String = "", name: String = "", id: String = "", label: String = "", value: String? = nil) {
            self.r = r
            self.type = type
            self.ac = ac
            self.name = name
            self.id = id
            self.label = label
            self.value = value
        }

        package var rect: CGRect { r.count == 4 ? CGRect(x: r[0], y: r[1], width: r[2], height: r[3]) : .null }
    }

    /// A text node on screen: its index in the script's list, its text.
    package struct TextNode: Decodable, Equatable {
        package var k: Int
        package var t: String
    }

    /// The script's first answer.
    package struct Scan: Decodable {
        /// The viewport, CSS pixels, and where it is scrolled to.
        package var vw: Double
        package var vh: Double
        package var sx: Double
        package var sy: Double
        package var fields: [Field]
        package var texts: [TextNode]
        /// Frames on screen it couldn't read (another origin's).
        package var unread: Int
    }

    // MARK: What is secret (pure)

    /// A label's words that say what it asks for is a secret.
    package static let labelWords: Set<String> = ["PASSWORD", "PASSWD", "PASSPHRASE", "PASSCODE", "SECRET", "TOKEN", "PIN", "OTP", "CVV", "CVC"]
    /// `<word> KEY` in a label: an API key, a secret key.
    package static let keyKinds: Set<String> = ["API", "SECRET", "PRIVATE", "ACCESS", "LICENSE", "SIGNING", "ENCRYPTION"]
    /// The `autocomplete` tokens of a secret.
    package static let secretAutocomplete: Set<String> = ["current-password", "new-password", "one-time-code"]

    /// Whether `field` is boxed: by what it is, else by what it shows.
    package static func isSensitive(_ field: Field, values: [String]) -> Bool {
        if field.type.lowercased() == "password" { return true }
        let autocomplete = field.ac.lowercased().split(whereSeparator: \.isWhitespace).map(String.init)
        if autocomplete.contains(where: { secretAutocomplete.contains($0) || $0.hasPrefix("cc-") }) { return true }
        for name in [field.name, field.id] where !name.isEmpty {
            if Secrets.isSecret(name) || Secrets.namesPassword(name) { return true }
        }
        if labelSaysSecret(field.label) { return true }
        if let value = field.value, !value.isEmpty {
            return !Secrets.tokenRanges(in: value).isEmpty || !Secrets.valueRanges(values, in: value).isEmpty
        }
        return false
    }

    /// "Password", "API key", "One-time code (OTP)": a label's words.
    package static func labelSaysSecret(_ label: String) -> Bool {
        let words = Secrets.tokens(label)
        if words.contains(where: labelWords.contains) { return true }
        return zip(words, words.dropFirst()).contains { keyKinds.contains($0) && $1 == "KEY" }
    }

    /// Where in a text node's text a box goes: token shapes and the
    /// values, joined.
    package static func textRanges(_ text: String, values: [String]) -> [NSRange] {
        Secrets.joined(Secrets.tokenRanges(in: text) + Secrets.valueRanges(values, in: text))
    }

    /// The secret values of a terminal tab's environment as Overterm knows
    /// it: the app's own, which every pane starts with, each pane's own
    /// (`TerminalView.environment`) and a pod tab's (`kubePodEnv`). What a
    /// shell exported after it started isn't known here.
    @MainActor package static func secretValues(of tab: Tab, app: [String: String] = ProcessInfo.processInfo.environment) -> [String] {
        var entries = app.map { (key: $0.key, value: $0.value) }
        for pane in tab.terminals {
            entries += pane.environment.map { (key: $0.key, value: $0.value) }
            entries += pane.kubePodEnv
        }
        return values(entries)
    }

    /// The secret values of an environment, as `Secrets` finds them, each once.
    package static func values(env: [String: String]) -> [String] { values(env.map { (key: $0.key, value: $0.value) }) }

    private static func values(_ entries: [(key: String, value: String)]) -> [String] {
        Secrets.values(in: entries).reduce(into: [String]()) { if !$0.contains($1) { $0.append($1) } }
    }

    /// Regions — each one field or one match, its rectangles — less those
    /// lying wholly inside another's (a value inside a token): what is
    /// counted. Empty rectangles dropped.
    package static func distinct(_ regions: [[CGRect]]) -> [[CGRect]] {
        let kept = regions.map { $0.filter { !$0.isNull && $0.width > 0 && $0.height > 0 } }.filter { !$0.isEmpty }
        var out: [[CGRect]] = []
        for (index, region) in kept.enumerated() {
            let others = kept.enumerated().filter { $0.offset != index }
            let inside = region.allSatisfy { rect in
                others.contains { other in
                    // Of two the same, the first stays.
                    (other.element != region || other.offset < index) && other.element.contains { $0.contains(rect) }
                }
            }
            if !inside { out.append(region) }
        }
        return out
    }

    /// The regions' rectangles in the picture's pixels, top-left origin:
    /// scaled from the viewport, padded, clipped to the picture.
    package static func pixelRects(_ regions: [[CGRect]], viewport: CGSize, image: CGSize) -> [CGRect] {
        guard viewport.width > 0, viewport.height > 0 else { return [] }
        let sx = image.width / viewport.width
        let sy = image.height / viewport.height
        let bounds = CGRect(origin: .zero, size: image)
        return regions.flatMap { $0 }.compactMap { rect in
            let scaled = CGRect(x: rect.minX * sx, y: rect.minY * sy, width: rect.width * sx, height: rect.height * sy)
                .insetBy(dx: -padding * sx, dy: -padding * sy).integral.intersection(bounds)
            return scaled.isNull || scaled.isEmpty ? nil : scaled
        }
    }

    /// `image` with an opaque box over each of `boxes` (pixels, top-left
    /// origin).
    package static func draw(_ boxes: [CGRect], on image: CGImage) -> CGImage? {
        let width = image.width
        let height = image.height
        guard
            let context = CGContext(
                data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                space: CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return nil }
        context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
        context.setFillColor(boxColor)
        context.setBlendMode(.copy)
        for box in boxes {
            context.fill(CGRect(x: box.minX, y: CGFloat(height) - box.maxY, width: box.width, height: box.height))
        }
        return context.makeImage()
    }

    /// `image`'s pixels as sRGB RGBA bytes, row by row from the top: what
    /// the tests read a box's colour in.
    package static func rgba(_ image: CGImage) -> [UInt8] {
        let width = image.width
        let height = image.height
        var bytes = [UInt8](repeating: 0, count: width * height * 4)
        bytes.withUnsafeMutableBytes { buffer in
            guard
                let context = CGContext(
                    data: buffer.baseAddress, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
                    space: CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB(),
                    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
            else { return }
            context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
        }
        return bytes
    }

    /// Whether the pixel at (x, y), top-left origin, of `rgba`'s bytes is a box's.
    package static func isBox(_ bytes: [UInt8], width: Int, x: Int, y: Int) -> Bool {
        let at = (y * width + x) * 4
        guard at >= 0, at + 3 < bytes.count else { return false }
        let box = boxColor.components ?? [0, 0, 0, 1]
        return (0..<3).allSatisfy { abs(Int(bytes[at + $0]) - Int((box[$0] * 255).rounded())) <= 2 } && bytes[at + 3] == 255
    }

    /// A PNG of `image`.
    package static func png(_ image: CGImage) -> Data? {
        NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])
    }

    /// What a picture says of itself: how many regions were hidden, and
    /// that it may not be all.
    package static func summary(hidden: Int, masked: Bool, unreadFrames: Int) -> String {
        guard masked else { return "Not masked: the page as it shows." }
        var text = hidden == 1 ? "1 region hidden" : "\(hidden) regions hidden"
        if unreadFrames > 0 {
            text += unreadFrames == 1 ? "; 1 embedded frame from another site could not be read" : "; \(unreadFrames) embedded frames from other sites could not be read"
        }
        return text + " — password and secret fields, token-shaped text and this tab's secret env values; masking may miss some."
    }

    /// The thumbnail's caption.
    package static func caption(hidden: Int, masked: Bool) -> String {
        guard masked else { return "Not masked" }
        return hidden == 1 ? "1 region hidden" : "\(hidden) regions hidden"
    }

    // MARK: The scripts

    /// Reads the fields and the text on screen, in the top frame and the
    /// frames of its origin, open shadow roots too; keeps the text nodes
    /// (in this world's own global) for `rectsScript`. JSON.
    package static let scanScript = """
        const vw = window.innerWidth, vh = window.innerHeight;
        const state = { nodes: [], texts: [], offs: [] };
        window.__overtermMask = state;
        const fields = [], texts = [];
        let unread = 0;
        const skip = new Set(['SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE']);
        const seen = new Map();
        const onScreen = (r, ox, oy) => r.width > 0 && r.height > 0 && r.right + ox > 0 && r.bottom + oy > 0 && r.left + ox < vw && r.top + oy < vh;
        const labelOf = (el) => {
          const parts = [];
          try { if (el.labels) for (const l of el.labels) parts.push(l.textContent || ''); } catch (e) {}
          parts.push(el.getAttribute('aria-label') || '', el.getAttribute('placeholder') || '', el.getAttribute('title') || '');
          const by = el.getAttribute('aria-labelledby');
          if (by) for (const id of by.split(/\\s+/)) { const n = el.ownerDocument.getElementById(id); if (n) parts.push(n.textContent || ''); }
          return parts.join(' ').replace(/\\s+/g, ' ').trim().slice(0, 300);
        };
        const scan = (root, ox, oy, depth) => {
          if (depth > 8) return;
          for (const el of root.querySelectorAll('input, textarea, select')) {
            const r = el.getBoundingClientRect();
            if (!onScreen(r, ox, oy)) continue;
            const type = (el.getAttribute('type') || '').toLowerCase();
            let value = null;
            if (type !== 'password' && el.type !== 'password') {
              value = el.tagName === 'SELECT' ? (el.selectedOptions[0] ? el.selectedOptions[0].text : '') : String(el.value || '');
            }
            fields.push({ r: [r.left + ox, r.top + oy, r.width, r.height], type: el.type === 'password' ? 'password' : type,
              ac: el.getAttribute('autocomplete') || '', name: el.getAttribute('name') || '', id: el.id || '', label: labelOf(el), value });
          }
          const walker = (root.ownerDocument || root).createTreeWalker(root, NodeFilter.SHOW_TEXT);
          for (let node = walker.nextNode(); node; node = walker.nextNode()) {
            const parent = node.parentElement;
            if (!parent || skip.has(parent.tagName) || node.data.trim().length < 4) continue;
            let visible = seen.get(parent);
            if (visible === undefined) { visible = onScreen(parent.getBoundingClientRect(), ox, oy); seen.set(parent, visible); }
            if (!visible) continue;
            const k = state.nodes.length;
            state.nodes.push(node); state.texts.push(node.data); state.offs.push([ox, oy]);
            texts.push({ k, t: node.data });
          }
          for (const el of root.querySelectorAll('*')) {
            if (el.shadowRoot) scan(el.shadowRoot, ox, oy, depth + 1);
            if (el.tagName === 'IFRAME' || el.tagName === 'FRAME') {
              const r = el.getBoundingClientRect();
              if (!onScreen(r, ox, oy)) continue;
              let doc = null;
              try { doc = el.contentDocument; } catch (e) { doc = null; }
              if (doc && doc.documentElement) scan(doc, ox + r.left + el.clientLeft, oy + r.top + el.clientTop, depth + 1);
              else unread += 1;
            }
          }
        };
        scan(document, 0, 0, 0);
        return JSON.stringify({ vw, vh, sx: window.scrollX, sy: window.scrollY, fields, texts, unread });
        """

    /// Each of `ranges` ([node, start, end] in UTF-16) as the rectangles
    /// it covers in the top viewport; null when a node changed since the
    /// scan. JSON.
    package static let rectsScript = """
        const state = window.__overtermMask;
        if (!state) return JSON.stringify(null);
        const out = [];
        for (const [k, a, b] of ranges) {
          const node = state.nodes[k];
          if (!node || !node.isConnected || node.data !== state.texts[k] || b > node.data.length) return JSON.stringify(null);
          const o = state.offs[k];
          const range = node.ownerDocument.createRange();
          range.setStart(node, a); range.setEnd(node, b);
          const rects = [];
          for (const c of range.getClientRects()) if (c.width > 0 && c.height > 0) rects.push([c.left + o[0], c.top + o[1], c.width, c.height]);
          out.push(rects);
        }
        window.__overtermMask = null;
        return JSON.stringify(out);
        """

    /// Where the viewport is now: compared with the scan's after the snapshot.
    package static let placeScript = """
        return JSON.stringify([window.innerWidth, window.innerHeight, window.scrollX, window.scrollY]);
        """
}

/// A screenshot of a browser page, and what was hidden in it.
package struct PageScreenshot: Sendable {
    package var png: Data
    /// Regions boxed out.
    package var hidden: Int
    package var masked: Bool
    /// Frames from another origin on screen that couldn't be read.
    package var unreadFrames: Int

    package init(png: Data, hidden: Int = 0, masked: Bool = false, unreadFrames: Int = 0) {
        self.png = png
        self.hidden = hidden
        self.masked = masked
        self.unreadFrames = unreadFrames
    }

    package var summary: String { ScreenshotMask.summary(hidden: hidden, masked: masked, unreadFrames: unreadFrames) }
    package var caption: String { ScreenshotMask.caption(hidden: hidden, masked: masked) }
}
