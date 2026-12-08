import AppKit
import WebKit

/// The element picker (BROW-N2): the toolbar's pointer turns pick mode on,
/// the element under the pointer is outlined, a click picks it — the page
/// never gets that click — and Ask an Agent opens with what the pick read:
/// a selector, its HTML without what was typed into it, its box, its
/// accessible role and name, its visible text, a guess at its source file
/// and a picture cut to it.
///
/// The script runs in `BrowserElementPick.world`, where the page's scripts
/// can see neither it nor the handler it answers on; it reads the DOM and
/// attributes, and calls nothing of the page's. What it reads is decided
/// here, in pure functions: which selector, what is left of the HTML, who
/// the element is, where the picture is cut.
package enum BrowserElementPicker {
    /// The message handler's name, in `BrowserElementPick.world` only.
    package static let handler = "overtermPick"
    /// CSS pixels of page kept around the element in its picture.
    package static let padding: CGFloat = 12
    /// How much HTML the script hands over; the brief keeps less
    /// (`BrowserAgentBrief.htmlLimit`).
    package static let scriptHTMLLimit = 60_000

    // MARK: What a pick read

    /// One element of the path from the picked element up to the document.
    package struct Node: Decodable, Equatable, Sendable {
        package var tag: String
        package var id = ""
        /// The document has that id once.
        package var idUnique = false
        /// A test attribute's name (`data-testid`…) and value.
        package var testAttr = ""
        package var testID = ""
        package var testUnique = false
        package var classes: [String] = []
        /// Its place among its parent's children of the same tag, from 1.
        package var nth = 1
        /// How many of them there are.
        package var sameType = 1

        package init(
            tag: String, id: String = "", idUnique: Bool = false, testAttr: String = "", testID: String = "", testUnique: Bool = false, classes: [String] = [],
            nth: Int = 1, sameType: Int = 1
        ) {
            self.tag = tag
            self.id = id
            self.idUnique = idUnique
            self.testAttr = testAttr
            self.testID = testID
            self.testUnique = testUnique
            self.classes = classes
            self.nth = nth
            self.sameType = sameType
        }

        package init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            tag = try c.decode(String.self, forKey: .tag)
            id = try c.decodeIfPresent(String.self, forKey: .id) ?? ""
            idUnique = try c.decodeIfPresent(Bool.self, forKey: .idUnique) ?? false
            testAttr = try c.decodeIfPresent(String.self, forKey: .testAttr) ?? ""
            testID = try c.decodeIfPresent(String.self, forKey: .testID) ?? ""
            testUnique = try c.decodeIfPresent(Bool.self, forKey: .testUnique) ?? false
            classes = try c.decodeIfPresent([String].self, forKey: .classes) ?? []
            nth = try c.decodeIfPresent(Int.self, forKey: .nth) ?? 1
            sameType = try c.decodeIfPresent(Int.self, forKey: .sameType) ?? 1
        }

        private enum CodingKeys: String, CodingKey { case tag, id, idUnique, testAttr, testID, testUnique, classes, nth, sameType }
    }

    /// The attributes an element's role and name are read from.
    package struct Attributes: Decodable, Equatable, Sendable {
        package var role: String?
        package var ariaLabel: String?
        /// The text of what `aria-labelledby` names.
        package var labelledBy: String?
        /// Its `<label>`'s text.
        package var label: String?
        package var alt: String?
        package var title: String?
        package var placeholder: String?
        package var type: String?
        package var href: Bool?

        package init(
            role: String? = nil, ariaLabel: String? = nil, labelledBy: String? = nil, label: String? = nil, alt: String? = nil, title: String? = nil,
            placeholder: String? = nil, type: String? = nil, href: Bool? = nil
        ) {
            self.role = role
            self.ariaLabel = ariaLabel
            self.labelledBy = labelledBy
            self.label = label
            self.alt = alt
            self.title = title
            self.placeholder = placeholder
            self.type = type
            self.href = href
        }
    }

    /// A `data-` attribute of the element or an ancestor (`depth` levels
    /// up) that may name a source file.
    package struct Hint: Decodable, Equatable, Sendable {
        package var name: String
        package var value: String
        package var depth: Int

        package init(name: String, value: String, depth: Int) {
            self.name = name
            self.value = value
            self.depth = depth
        }
    }

    /// The frame a pick was in.
    package struct Frame: Decodable, Equatable, Sendable {
        /// `same-origin`: the element inside was read. `cross-origin`: only
        /// the frame element could be.
        package var kind: String
        /// The frame element's own path, in the page.
        package var path: [Node]

        package init(kind: String, path: [Node]) {
            self.kind = kind
            self.path = path
        }

        package var isCrossOrigin: Bool { kind != "same-origin" }
    }

    package struct Pick: Decodable, Equatable, Sendable {
        package var tag: String
        /// The element first, then each parent.
        package var path: [Node]
        package var frame: Frame?
        /// Its `outerHTML`, at most `scriptHTMLLimit` of `htmlLength`.
        package var html: String
        package var htmlLength: Int
        package var text: String
        package var attrs: Attributes
        package var hints: [Hint]
        /// Its box in the page's viewport, CSS pixels.
        package var x: Double
        package var y: Double
        package var width: Double
        package var height: Double
        /// The viewport, CSS pixels.
        package var vw: Double
        package var vh: Double

        package init(
            tag: String, path: [Node], frame: Frame? = nil, html: String, htmlLength: Int? = nil, text: String = "", attrs: Attributes = Attributes(),
            hints: [Hint] = [], x: Double = 0, y: Double = 0, width: Double = 0, height: Double = 0, vw: Double = 0, vh: Double = 0
        ) {
            self.tag = tag
            self.path = path
            self.frame = frame
            self.html = html
            self.htmlLength = htmlLength ?? html.utf16.count
            self.text = text
            self.attrs = attrs
            self.hints = hints
            self.x = x
            self.y = y
            self.width = width
            self.height = height
            self.vw = vw
            self.vh = vh
        }

        package var box: CGRect { CGRect(x: x, y: y, width: width, height: height) }
        package var selector: String { BrowserElementPicker.selector(path: path) }
        /// An input, a textarea or a select: what it holds is left out.
        package var holdsInput: Bool { ["input", "textarea", "select"].contains(tag.lowercased()) }
    }

    // MARK: The selector

    /// The shortest selector that finds the element: from the nearest
    /// unique id or test attribute — the element's own when it has one —
    /// else the path of tags, each with its place among its like siblings.
    package static func selector(path: [Node]) -> String {
        var parts: [String] = []
        for node in path.prefix(25) {
            if node.idUnique, isStable(id: node.id) {
                parts.insert("#" + cssIdentifier(node.id), at: 0)
                break
            }
            if node.testUnique, !node.testAttr.isEmpty, !node.testID.isEmpty {
                parts.insert("[\(node.testAttr)=\"\(cssString(node.testID))\"]", at: 0)
                break
            }
            var part = cssIdentifier(node.tag.isEmpty ? "*" : node.tag)
            if node.tag.isEmpty { part = "*" }
            part += node.classes.filter(isStable(className:)).prefix(2).map { "." + cssIdentifier($0) }.joined()
            if node.sameType > 1 { part += ":nth-of-type(\(max(1, node.nth)))" }
            parts.insert(part, at: 0)
        }
        return parts.joined(separator: " > ")
    }

    /// An id somebody wrote, not one a framework made for this render
    /// (React's `:r1:`, a long run of digits or hex): those are gone at the
    /// next load, and a selector made of one finds nothing.
    package static func isStable(id: String) -> Bool {
        guard !id.isEmpty, id.count <= 80, !id.contains(":") else { return false }
        return id.range(of: #"[0-9]{5,}|[0-9a-f]{12,}"#, options: [.regularExpression, .caseInsensitive]) == nil
    }

    /// A class a person wrote: not a CSS-in-JS hash or a utility with
    /// punctuation a selector would have to escape.
    package static func isStable(className: String) -> Bool {
        guard !className.isEmpty, className.count <= 40 else { return false }
        guard className.range(of: #"^[A-Za-z_][A-Za-z0-9_-]*$"#, options: .regularExpression) != nil else { return false }
        return className.range(of: #"[0-9]{4,}|^(css|sc|jsx|svelte|emotion)-[A-Za-z0-9]{4,}$"#, options: .regularExpression) == nil
    }

    /// `text` as a CSS identifier (`CSS.escape`'s rule, near enough).
    package static func cssIdentifier(_ text: String) -> String {
        var out = ""
        for (index, scalar) in text.unicodeScalars.enumerated() {
            let value = scalar.value
            let digit = (0x30...0x39).contains(value)
            let letter = (0x41...0x5A).contains(value) || (0x61...0x7A).contains(value)
            if value == 0 {
                out += "\u{FFFD}"
            } else if value < 0x20 || value == 0x7F || (digit && (index == 0 || (index == 1 && text.hasPrefix("-")))) {
                out += "\\" + String(value, radix: 16) + " "
            } else if letter || digit || value == 0x2D || value == 0x5F || value >= 0x80 {
                out.unicodeScalars.append(scalar)
            } else {
                out += "\\"
                out.unicodeScalars.append(scalar)
            }
        }
        return out == "-" ? "\\-" : out
    }

    /// `text` inside a double-quoted CSS string.
    package static func cssString(_ text: String) -> String {
        var out = ""
        for scalar in text.unicodeScalars {
            switch scalar {
            case "\"", "\\":
                out += "\\"
                out.unicodeScalars.append(scalar)
            case "\n", "\r", "\u{0C}": out += "\\" + String(scalar.value, radix: 16) + " "
            default: out.unicodeScalars.append(scalar)
            }
        }
        return out
    }

    // MARK: The HTML

    /// `html` without what was typed into it: every `<input>`'s `value`
    /// and every `<textarea>`'s text gone, whatever the field is for. A tag
    /// the HTML was cut in the middle of is read to the cut, so the half of
    /// a value left there goes too.
    package static func strippedHTML(_ html: String) -> String {
        let text = Array(html)
        var out = ""
        out.reserveCapacity(html.count)
        var index = 0
        while index < text.count {
            guard text[index] == "<", let name = fieldName(text, at: index + 1) else {
                out.append(text[index])
                index += 1
                continue
            }
            let (tag, end) = tagWithoutValue(text, from: index)
            out += tag
            index = end
            guard name == "textarea" else { continue }
            // Its text, to its closing tag or the cut.
            var close = index
            while close < text.count, !isClosingTextarea(text, at: close) { close += 1 }
            index = close
        }
        return out
    }

    /// `input` or `textarea` when a tag of that name starts at `index`.
    private static func fieldName(_ text: [Character], at index: Int) -> String? {
        for name in ["input", "textarea"] {
            let end = index + name.count
            guard end <= text.count, String(text[index..<end]).lowercased() == name else { continue }
            // The name ends there: `<inputs>` is somebody else's element.
            if end == text.count || text[end].isWhitespace || text[end] == ">" || text[end] == "/" { return name }
        }
        return nil
    }

    private static func isClosingTextarea(_ text: [Character], at index: Int) -> Bool {
        let close = Array("</textarea")
        guard index + close.count <= text.count else { return false }
        return String(text[index..<(index + close.count)]).lowercased() == String(close)
    }

    /// The tag starting at `start` with its `value` attribute left out, and
    /// where it ends — the `>` outside any quote, or the end of the text.
    private static func tagWithoutValue(_ text: [Character], from start: Int) -> (String, Int) {
        var out = ""
        var index = start + 1
        // The name.
        out.append("<")
        while index < text.count, !text[index].isWhitespace, text[index] != ">", text[index] != "/" {
            out.append(text[index])
            index += 1
        }
        while index < text.count {
            // Between attributes.
            var gap = ""
            while index < text.count, text[index].isWhitespace || text[index] == "/" {
                gap.append(text[index])
                index += 1
            }
            guard index < text.count else { break }
            if text[index] == ">" {
                out += gap + ">"
                return (out, index + 1)
            }
            var name = ""
            while index < text.count, !text[index].isWhitespace, text[index] != "=", text[index] != ">", text[index] != "/" {
                name.append(text[index])
                index += 1
            }
            var value = ""
            var probe = index
            while probe < text.count, text[probe].isWhitespace { probe += 1 }
            if probe < text.count, text[probe] == "=" {
                value = String(text[index...probe])
                index = probe + 1
                while index < text.count, text[index].isWhitespace {
                    value.append(text[index])
                    index += 1
                }
                if index < text.count, text[index] == "\"" || text[index] == "'" {
                    let quote = text[index]
                    value.append(quote)
                    index += 1
                    while index < text.count, text[index] != quote {
                        value.append(text[index])
                        index += 1
                    }
                    if index < text.count {
                        value.append(quote)
                        index += 1
                    }
                } else {
                    while index < text.count, !text[index].isWhitespace, text[index] != ">" {
                        value.append(text[index])
                        index += 1
                    }
                }
            }
            if name.lowercased() != "value" { out += gap + name + value }
        }
        return (out, index)
    }

    /// `html` stripped and cut to `limit` characters; `cut` when the brief
    /// holds less than the element's whole HTML (`total` UTF-16 units as
    /// the page counted it).
    package static func boundedHTML(_ html: String, total: Int, limit: Int) -> (text: String, cut: Bool) {
        let stripped = strippedHTML(html)
        let cutByScript = total > html.utf16.count
        guard stripped.count > limit else { return (stripped, cutByScript) }
        return (String(stripped.prefix(limit)), true)
    }

    // MARK: Role and name

    /// The element's role: the one it declares, else its tag's own.
    package static func role(tag: String, attrs: Attributes) -> String? {
        if let role = attrs.role?.trimmingCharacters(in: .whitespaces).split(separator: " ").first, !role.isEmpty { return String(role).lowercased() }
        let type = attrs.type?.lowercased() ?? "text"
        switch tag.lowercased() {
        case "a", "area": return attrs.href == true ? "link" : nil
        case "button", "summary": return "button"
        case "h1", "h2", "h3", "h4", "h5", "h6": return "heading"
        case "img": return "img"
        case "nav": return "navigation"
        case "main": return "main"
        case "header": return "banner"
        case "footer": return "contentinfo"
        case "aside": return "complementary"
        case "form": return "form"
        case "table": return "table"
        case "tr": return "row"
        case "td": return "cell"
        case "th": return "columnheader"
        case "ul", "ol": return "list"
        case "li": return "listitem"
        case "dialog": return "dialog"
        case "select": return "combobox"
        case "option": return "option"
        case "textarea": return "textbox"
        case "progress": return "progressbar"
        case "iframe", "frame": return "document"
        case "input":
            switch type {
            case "button", "submit", "reset", "image": return "button"
            case "checkbox": return "checkbox"
            case "radio": return "radio"
            case "range": return "slider"
            case "number": return "spinbutton"
            case "search": return "searchbox"
            case "hidden": return nil
            default: return "textbox"
            }
        default: return nil
        }
    }

    /// Its accessible name, the first of what gives one: `aria-labelledby`,
    /// `aria-label`, its label, `alt`, then — for what is named by its
    /// content — its text, then `title` and `placeholder`.
    package static func name(tag: String, attrs: Attributes, text: String, limit: Int = 200) -> String? {
        let role = role(tag: tag, attrs: attrs)
        let byContent = ["button", "link", "heading", "option", "listitem", "cell", "columnheader", "checkbox", "radio"].contains(role ?? "")
        let candidates = [attrs.labelledBy, attrs.ariaLabel, attrs.label, attrs.alt, byContent ? text : nil, attrs.title, attrs.placeholder]
        for candidate in candidates {
            guard let candidate else { continue }
            let flat = candidate.split(whereSeparator: \.isWhitespace).joined(separator: " ")
            if !flat.isEmpty { return flat.count > limit ? String(flat.prefix(limit)) + "…" : flat }
        }
        return nil
    }

    // MARK: The source file, a guess

    /// Where the element may come from in the checkout, as a dev build's
    /// attribute says it.
    package struct Source: Equatable, Sendable {
        package var file: String?
        package var line: Int?
        package var column: Int?
        package var component: String?
        /// The attribute that said so, and how many parents up it was.
        package var attribute: String
        package var depth: Int

        /// `src/App.tsx:12:5`, or the component's name alone.
        package var text: String {
            var out = file ?? ""
            if !out.isEmpty, let line { out += ":\(line)" + (column.map { ":\($0)" } ?? "") }
            if let component { out += out.isEmpty ? "component \(component)" : " (component \(component))" }
            return out
        }
    }

    /// The nearest hint that names a file — the element's own before a
    /// parent's — with the component's name when another says it. Best
    /// effort: these attributes are whatever the project's dev tooling
    /// writes (react-dev-inspector, code-inspector, Vue's inspector, Astro,
    /// LocatorJS-style `data-source`…), and a production build has none.
    package static func source(hints: [Hint]) -> Source? {
        let byDepth = Dictionary(grouping: hints, by: \.depth)
        var component: String?
        for depth in byDepth.keys.sorted() {
            let level = Dictionary(byDepth[depth, default: []].map { ($0.name.lowercased(), clean($0.value)) }, uniquingKeysWith: { first, _ in first })
            if component == nil {
                component = ["data-component", "data-component-name", "data-inspector-component"].compactMap { level[$0] }.first { !$0.isEmpty && !$0.contains("/") }
            }
            func found(_ attribute: String, _ file: String, line: Int? = nil, column: Int? = nil) -> Source {
                Source(file: file, line: line, column: column, component: component, attribute: attribute, depth: depth)
            }
            // A file with its line and column beside it.
            for (file, line, column) in [
                ("data-inspector-relative-path", "data-inspector-line", "data-inspector-column"),
                ("data-astro-source-file", "data-astro-source-loc", ""), ("data-source-file", "data-source-line", "data-source-column"),
                ("data-component-file", "data-component-line", "data-component-column"), ("data-file", "data-line", "data-column"),
            ] {
                guard let path = level[file], looksLikeFile(path) else { continue }
                let place = parse(path)
                if let loc = level[line], let numbers = Optional(loc.split(separator: ":").compactMap { Int($0) }), let first = numbers.first {
                    return found(file, place.file, line: first, column: numbers.count > 1 ? numbers[1] : level[column].flatMap { Int($0) })
                }
                return found(file, place.file, line: place.line, column: place.column)
            }
            // One attribute with all of it: `path:line:column`.
            for name in [
                "data-insp-path", "data-v-inspector", "data-source", "data-source-loc", "data-source-path", "data-sourcefile", "data-loc", "data-component-path",
                "data-locator", "data-inspector-path",
            ] {
                guard let value = level[name] else { continue }
                let place = parse(value)
                if looksLikeFile(place.file) { return found(name, place.file, line: place.line, column: place.column) }
            }
        }
        guard let component, let first = hints.min(by: { $0.depth < $1.depth }) else { return nil }
        return Source(file: nil, line: nil, column: nil, component: component, attribute: "data-component", depth: first.depth)
    }

    private static func clean(_ value: String) -> String {
        String(value.split(whereSeparator: \.isNewline).first ?? "").trimmingCharacters(in: .whitespaces)
    }

    /// A path with an extension, not a sentence or a URL with a query.
    private static func looksLikeFile(_ text: String) -> Bool {
        guard !text.isEmpty, text.count <= 300, !text.contains(" ") || text.contains("/") else { return false }
        return text.range(of: #"\.[A-Za-z0-9]{1,8}$"#, options: .regularExpression) != nil
    }

    /// `path:line:column` — code-inspector's has the tag after it — apart.
    package static func parse(_ value: String) -> (file: String, line: Int?, column: Int?) {
        guard let regex = try? NSRegularExpression(pattern: #"^(.*?):(\d+)(?::(\d+))?(?::[A-Za-z][\w.-]*)?$"#) else { return (value, nil, nil) }
        let text = value as NSString
        guard let match = regex.firstMatch(in: value, range: NSRange(location: 0, length: text.length)) else { return (value, nil, nil) }
        let column = match.range(at: 3).location == NSNotFound ? nil : Int(text.substring(with: match.range(at: 3)))
        return (text.substring(with: match.range(at: 1)), Int(text.substring(with: match.range(at: 2))), column)
    }

    // MARK: The picture

    /// The page's viewport in CSS pixels, from the view: its size over the
    /// scale Device Mode draws it at (a 393-wide phone shown at 60% is a
    /// 236-point view).
    package static func viewport(viewSize: CGSize, scale: CGFloat) -> CGSize {
        let scale = scale > 0 ? scale : 1
        return CGSize(width: viewSize.width / scale, height: viewSize.height / scale)
    }

    /// Where `box` (CSS pixels in a `viewport`-sized page) and `padding`
    /// around it are in a picture of the whole viewport `image` pixels
    /// large: whole pixels, kept inside the picture; nil when the box is
    /// off it. The picture's pixels per CSS pixel are the screen's ratio
    /// times any view scale, which is why it is measured, not assumed.
    package static func cropRect(box: CGRect, padding: CGFloat, viewport: CGSize, image: CGSize) -> CGRect? {
        guard viewport.width > 0, image.width >= 1, image.height >= 1, box.width > 0, box.height > 0 else { return nil }
        let scale = image.width / viewport.width
        let wanted = box.insetBy(dx: -padding, dy: -padding)
        let pixels = CGRect(x: wanted.minX * scale, y: wanted.minY * scale, width: wanted.width * scale, height: wanted.height * scale)
            .integral.intersection(CGRect(origin: .zero, size: image))
        guard !pixels.isNull, pixels.width >= 1, pixels.height >= 1 else { return nil }
        return pixels
    }

    // MARK: The script

    /// Pick mode on, in `BrowserElementPick.world`: a layer over the page
    /// takes the pointer, so nothing of the page's is pressed; the element
    /// under it — found through the layer, into a same-origin frame — is
    /// outlined; a click reads it and posts it with `token`; Esc cancels.
    /// Only a real press picks (`isTrusted`): the page's own made-up events
    /// do nothing. `window.__overtermPicker` (this world's alone) is how
    /// the app stops it and how a scenario picks without a pointer.
    package static let startScript = """
        if (window.__overtermPicker) window.__overtermPicker.stop();
        const post = m => { try { window.webkit.messageHandlers.\(handler).postMessage(m); } catch (e) {} };
        const attr = (n, a) => { const v = n.getAttribute(a); return v === null ? null : String(v).slice(0, 200); };
        const host = document.createElement('div');
        host.setAttribute('data-overterm-picker', '');
        host.setAttribute('aria-hidden', 'true');
        host.style.cssText = 'all:initial;position:fixed;left:0;top:0;right:0;bottom:0;z-index:2147483647;cursor:crosshair;background:transparent;';
        const outline = document.createElement('div');
        outline.style.cssText = 'all:initial;position:fixed;pointer-events:none;box-sizing:border-box;border:2px solid #0a84ff;background:rgba(10,132,255,0.16);border-radius:2px;display:none;';
        const label = document.createElement('div');
        label.style.cssText = 'all:initial;position:fixed;pointer-events:none;display:none;font:11px -apple-system,sans-serif;color:#fff;background:#0a84ff;padding:1px 5px;border-radius:3px;white-space:nowrap;';
        host.appendChild(outline);
        host.appendChild(label);

        const under = (doc, x, y) => {
          for (const e of doc.elementsFromPoint(x, y)) { if (e !== host && !host.contains(e)) return e; }
          return null;
        };
        const locate = (x, y) => {
          let el = under(document, x, y), frame = null, ox = 0, oy = 0;
          if (el && (el.localName === 'iframe' || el.localName === 'frame')) {
            let doc = null;
            try { doc = el.contentDocument; } catch (e) {}
            if (doc && doc.documentElement) {
              const r = el.getBoundingClientRect();
              const fx = r.left + el.clientLeft, fy = r.top + el.clientTop;
              const inner = doc.elementFromPoint(x - fx, y - fy);
              if (inner) { frame = {kind: 'same-origin', el}; ox = fx; oy = fy; el = inner; }
            } else {
              frame = {kind: 'cross-origin', el};
            }
          }
          return el ? {el, frame, ox, oy} : null;
        };
        const boxOf = found => {
          const r = found.el.getBoundingClientRect();
          return {x: r.left + found.ox, y: r.top + found.oy, width: r.width, height: r.height};
        };
        let shown = null;
        const show = found => {
          shown = found;
          if (!found) { outline.style.display = 'none'; label.style.display = 'none'; return; }
          const b = boxOf(found);
          outline.style.left = b.x + 'px'; outline.style.top = b.y + 'px';
          outline.style.width = b.width + 'px'; outline.style.height = b.height + 'px';
          outline.style.display = 'block';
          label.textContent = found.el.localName + '  ' + Math.round(b.width) + ' × ' + Math.round(b.height) + (found.frame ? '  · in a frame' : '');
          label.style.left = Math.max(0, b.x) + 'px';
          label.style.top = (b.y >= 18 ? b.y - 18 : Math.min(window.innerHeight - 18, b.y + b.height + 2)) + 'px';
          label.style.display = 'block';
        };

        const tests = ['data-testid', 'data-test-id', 'data-test', 'data-cy', 'data-qa'];
        const pathOf = el => {
          const doc = el.ownerDocument;
          const count = s => { try { return doc.querySelectorAll(s).length; } catch (e) { return 0; } };
          const path = [];
          for (let n = el; n && n.nodeType === 1 && n !== doc.documentElement && path.length < 40; n = n.parentElement) {
            const node = {tag: n.localName, id: attr(n, 'id') || '', idUnique: false, testAttr: '', testID: '', testUnique: false,
              classes: Array.from(n.classList).slice(0, 4).map(c => String(c).slice(0, 80)), nth: 1, sameType: 1};
            if (node.id) node.idUnique = count('#' + CSS.escape(node.id)) === 1;
            for (const a of tests) {
              const v = attr(n, a);
              if (!v) continue;
              node.testAttr = a; node.testID = v;
              node.testUnique = count('[' + a + '="' + v.replace(/["\\\\]/g, '\\\\$&') + '"]') === 1;
              break;
            }
            const parent = n.parentElement;
            if (parent) {
              let same = 0, at = 0;
              for (let c = parent.firstElementChild; c; c = c.nextElementSibling) {
                if (c.localName !== n.localName) continue;
                same += 1;
                if (c === n) at = same;
              }
              node.nth = at || 1; node.sameType = same || 1;
            }
            path.push(node);
          }
          return path;
        };
        const skipped = new Set(['textarea', 'input', 'select', 'option', 'script', 'style', 'noscript', 'template']);
        const textOf = el => {
          if (skipped.has(el.localName)) return '';
          const walker = el.ownerDocument.createTreeWalker(el, NodeFilter.SHOW_TEXT);
          let out = '', n;
          while ((n = walker.nextNode()) && out.length < 4000) {
            let ok = true;
            for (let q = n.parentElement; q && q !== el; q = q.parentElement) { if (skipped.has(q.localName)) { ok = false; break; } }
            const parent = n.parentElement;
            if (!ok || (parent && parent.checkVisibility && !parent.checkVisibility())) continue;
            const t = String(n.nodeValue || '').replace(/\\s+/g, ' ').trim();
            if (t) out += (out ? ' ' : '') + t;
          }
          return out.slice(0, 4000);
        };
        const attrsOf = el => {
          const doc = el.ownerDocument;
          const by = (attr(el, 'aria-labelledby') || '').split(/\\s+/).filter(Boolean).slice(0, 4)
            .map(id => { const t = doc.getElementById(id); return t ? textOf(t) : ''; }).join(' ').trim();
          let labelText = '';
          try { if (el.labels) labelText = Array.from(el.labels).slice(0, 2).map(textOf).join(' ').trim(); } catch (e) {}
          return {role: attr(el, 'role'), ariaLabel: attr(el, 'aria-label'), labelledBy: by.slice(0, 200) || null, label: labelText.slice(0, 200) || null,
            alt: attr(el, 'alt'), title: attr(el, 'title'), placeholder: attr(el, 'placeholder'), type: attr(el, 'type'), href: el.hasAttribute('href')};
        };
        const hintsOf = el => {
          const hints = [];
          let depth = 0;
          for (let n = el; n && n.nodeType === 1 && depth < 15 && hints.length < 24; n = n.parentElement, depth++) {
            for (const a of Array.from(n.attributes)) {
              const name = String(a.name).toLowerCase();
              if (!name.startsWith('data-') || !/(source|file|inspector|insp-|component|locator|-loc$)/.test(name)) continue;
              hints.push({name, value: String(a.value).slice(0, 300), depth});
            }
          }
          return hints;
        };
        const describe = found => {
          const el = found.el, b = boxOf(found);
          const html = String(el.outerHTML || '');
          return {tag: el.localName, path: pathOf(el),
            frame: found.frame ? {kind: found.frame.kind, path: found.frame.kind === 'same-origin' ? pathOf(found.frame.el) : []} : null,
            html: html.slice(0, \(scriptHTMLLimit)), htmlLength: html.length, text: textOf(el), attrs: attrsOf(el), hints: hintsOf(el),
            x: b.x, y: b.y, width: b.width, height: b.height, vw: window.innerWidth, vh: window.innerHeight};
        };

        const swallow = e => { e.preventDefault(); e.stopImmediatePropagation(); };
        const pressed = ['mousedown', 'mouseup', 'pointerdown', 'pointerup', 'dblclick', 'auxclick', 'contextmenu', 'touchstart', 'touchend'];
        const onPress = e => { if (e.isTrusted) swallow(e); };
        const onMove = e => { if (e.isTrusted) show(locate(e.clientX, e.clientY)); };
        const onShift = () => show(null);
        const pickAt = (x, y) => {
          const found = locate(x, y);
          if (!found) return false;
          const payload = JSON.stringify(describe(found));
          stop();
          post({type: 'pick', token, payload});
          return true;
        };
        const onClick = e => {
          if (!e.isTrusted) return;
          swallow(e);
          pickAt(e.clientX, e.clientY);
        };
        const onKey = e => {
          if (!e.isTrusted || e.key !== 'Escape') return;
          swallow(e);
          stop();
          post({type: 'cancel', token});
        };
        function stop() {
          for (const name of pressed) window.removeEventListener(name, onPress, true);
          window.removeEventListener('click', onClick, true);
          window.removeEventListener('mousemove', onMove, true);
          window.removeEventListener('keydown', onKey, true);
          window.removeEventListener('scroll', onShift, true);
          window.removeEventListener('resize', onShift, true);
          host.remove();
          if (window.__overtermPicker === api) delete window.__overtermPicker;
        }
        const centre = selector => {
          const el = document.querySelector(selector);
          if (!el) return null;
          const r = el.getBoundingClientRect();
          return [r.left + r.width / 2, r.top + r.height / 2];
        };
        const api = {
          stop,
          // A scenario's pointer: what the layer would do for one at the
          // middle of `selector`'s element, or at a point.
          hover: selector => {
            const c = centre(selector);
            if (!c) return null;
            show(locate(c[0], c[1]));
            return shown ? JSON.stringify({tag: shown.el.localName, shown: outline.style.display === 'block', box: boxOf(shown)}) : null;
          },
          pick: selector => { const c = centre(selector); return c ? pickAt(c[0], c[1]) : false; },
          pickAt,
        };
        for (const name of pressed) window.addEventListener(name, onPress, true);
        window.addEventListener('click', onClick, true);
        window.addEventListener('mousemove', onMove, true);
        window.addEventListener('keydown', onKey, true);
        window.addEventListener('scroll', onShift, true);
        window.addEventListener('resize', onShift, true);
        (document.documentElement || document).appendChild(host);
        window.__overtermPicker = api;
        return 'on';
        """

    /// Pick mode off: the layer and its listeners gone.
    package static let stopScript = """
        if (window.__overtermPicker) window.__overtermPicker.stop();
        return 'off';
        """
}
