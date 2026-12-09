import Foundation

/// An Obsidian canvas: a `.canvas` file in JSON Canvas 1.0's format
/// (jsoncanvas.org) — cards laid out on an infinite plane, joined by edges.
/// Read only: Overterm never writes one, so nothing of the file is at risk.
/// Pure: what isn't the spec's, or is missing a field the spec requires, is
/// left out rather than guessed.
package struct CanvasFile: Equatable, Sendable {
    package enum Side: String, Sendable { case top, right, bottom, left }
    package enum End: String, Sendable { case none, arrow }

    package enum Kind: Equatable, Sendable {
        /// Markdown.
        case text(String)
        /// A file of the vault by its path from the root; `subpath` is
        /// `#Heading` or `#^block`, or nil.
        case file(path: String, subpath: String?)
        case link(url: String)
        case group(label: String?, background: String?, backgroundStyle: String?)
    }

    package struct Node: Equatable, Sendable {
        package var id: String
        package var kind: Kind
        package var x: Double
        package var y: Double
        package var width: Double
        package var height: Double
        /// A preset (`"1"`…`"6"`) or `#rrggbb` — anything else dropped.
        package var color: String?
    }

    package struct Edge: Equatable, Sendable {
        package var id: String
        package var fromNode: String
        package var fromSide: Side?
        package var fromEnd: End
        package var toNode: String
        package var toSide: Side?
        package var toEnd: End
        package var color: String?
        package var label: String?
    }

    /// In the file's order: the first drawn lowest.
    package var nodes: [Node] = []
    package var edges: [Edge] = []

    /// A canvas bigger than this isn't read (Obsidian's are kilobytes).
    package static let readLimit = 20 << 20

    package init(nodes: [Node] = [], edges: [Edge] = []) {
        self.nodes = nodes
        self.edges = edges
    }

    /// The file's text read; nil when it isn't a JSON object. An empty file
    /// is an empty canvas, as Obsidian makes a new one.
    package static func parse(_ text: String) -> CanvasFile? {
        if text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return CanvasFile() }
        guard let object = try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any] else { return nil }
        var canvas = CanvasFile()
        var ids = Set<String>()
        for raw in object["nodes"] as? [Any] ?? [] {
            guard let raw = raw as? [String: Any], let node = node(raw), ids.insert(node.id).inserted else { continue }
            canvas.nodes.append(node)
        }
        var edgeIDs = Set<String>()
        for raw in object["edges"] as? [Any] ?? [] {
            guard let raw = raw as? [String: Any], let edge = edge(raw), ids.contains(edge.fromNode), ids.contains(edge.toNode),
                edgeIDs.insert(edge.id).inserted
            else { continue }
            canvas.edges.append(edge)
        }
        return canvas
    }

    private static func node(_ raw: [String: Any]) -> Node? {
        guard let id = raw["id"] as? String, let type = raw["type"] as? String,
            let x = number(raw["x"]), let y = number(raw["y"]), let width = number(raw["width"]), let height = number(raw["height"])
        else { return nil }
        let kind: Kind
        switch type {
        case "text":
            guard let text = raw["text"] as? String else { return nil }
            kind = .text(text)
        case "file":
            guard let file = raw["file"] as? String, !file.isEmpty else { return nil }
            let subpath = (raw["subpath"] as? String).flatMap { $0.hasPrefix("#") && $0.count > 1 ? $0 : nil }
            kind = .file(path: file, subpath: subpath)
        case "link":
            guard let url = raw["url"] as? String else { return nil }
            kind = .link(url: url)
        case "group":
            let style = (raw["backgroundStyle"] as? String).flatMap { ["cover", "ratio", "repeat"].contains($0) ? $0 : nil }
            kind = .group(label: raw["label"] as? String, background: raw["background"] as? String, backgroundStyle: style)
        default:
            return nil
        }
        return Node(id: id, kind: kind, x: x, y: y, width: max(0, width), height: max(0, height), color: color(raw["color"]))
    }

    private static func edge(_ raw: [String: Any]) -> Edge? {
        guard let id = raw["id"] as? String, let from = raw["fromNode"] as? String, let to = raw["toNode"] as? String else { return nil }
        return Edge(
            id: id, fromNode: from, fromSide: (raw["fromSide"] as? String).flatMap(Side.init(rawValue:)),
            fromEnd: (raw["fromEnd"] as? String).flatMap(End.init(rawValue:)) ?? .none,
            toNode: to, toSide: (raw["toSide"] as? String).flatMap(Side.init(rawValue:)),
            toEnd: (raw["toEnd"] as? String).flatMap(End.init(rawValue:)) ?? .arrow,
            color: color(raw["color"]), label: raw["label"] as? String)
    }

    /// The spec says integers; a file another tool wrote may have fractions.
    private static func number(_ value: Any?) -> Double? {
        guard let number = value as? NSNumber, CFGetTypeID(number) != CFBooleanGetTypeID() else { return nil }
        let double = number.doubleValue
        return double.isFinite ? double : nil
    }

    /// A preset `"1"`–`"6"` or a hex colour; nil for anything else — it
    /// goes into the page's style, so nothing but those.
    package static func color(_ value: Any?) -> String? {
        guard let string = value as? String else { return nil }
        if string.count == 1, let digit = Int(string), (1...6).contains(digit) { return string }
        let hex = string.dropFirst()
        guard string.hasPrefix("#"), [3, 4, 6, 8].contains(hex.count), hex.allSatisfy(\.isHexDigit) else { return nil }
        return string
    }

    // MARK: Links

    /// The files its cards show (their paths from the vault's root, a
    /// subpath as a heading or block) — Obsidian counts each as a link from
    /// the canvas, so the note shows the canvas among its backlinks.
    package var cardLinks: [NoteDocument.Link] {
        nodes.compactMap { node in
            guard case .file(let path, let subpath) = node.kind else { return nil }
            // Parsed as the embed it is, so the heading and block read as a note's do.
            let written = "![[" + path.replacingOccurrences(of: "]]", with: "") + (subpath ?? "") + "]]"
            guard var link = NoteParser.parse(written).links.first else { return nil }
            link.target = path
            link.range = NSRange(location: 0, length: 0)
            link.line = 0
            link.context = "Card: " + ((path as NSString).lastPathComponent as NSString).deletingPathExtension
            return link
        }
    }

    /// The links its text cards write, as a note's are read — a name meaning
    /// the file closest to the canvas.
    package var textLinks: [NoteDocument.Link] {
        nodes.flatMap { node -> [NoteDocument.Link] in
            guard case .text(let text) = node.kind else { return [] }
            return NoteParser.parse(text).links.map { link in
                var link = link
                link.range = NSRange(location: 0, length: 0)
                link.line = 0
                return link
            }
        }
    }
}
