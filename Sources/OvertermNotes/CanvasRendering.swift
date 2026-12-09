import Foundation

/// What the canvas page (`Resources/notes/canvas.html`) is handed for a
/// `.canvas` file: its cards with their places, each text card and each
/// note card already a `NoteRenderPayload` — its links resolved from the
/// canvas, as a click on one is followed — and its edges. The page lays
/// them out and draws each card's Markdown through the reading view's own
/// renderer and DOMPurify. Pure.
package enum CanvasRendering {
    /// Cards past this many aren't drawn; the page says so.
    package static let nodeLimit = 5_000
    /// Note cards drawn with their text; the rest show their name.
    package static let noteCardLimit = 200
    /// A note card's text is cut here.
    package static let noteCharacters = 50_000

    package static let audio: Set<String> = ["mp3", "m4a", "wav", "ogg", "flac", "aac"]
    package static let video: Set<String> = ["mp4", "m4v", "mov", "webm", "ogv"]

    /// What a file card shows, by the file it names.
    package static func kind(of path: String) -> String {
        let ext = (path as NSString).pathExtension.lowercased()
        if audio.contains(ext) { return "audio" }
        if video.contains(ext) { return "video" }
        return NoteItem.Kind(URL(fileURLWithPath: path)).rawValue
    }

    /// `#Heading` → `Heading`, `#^block` → `^block`, `#page=3` kept for a PDF.
    package static func anchor(_ subpath: String?) -> String? {
        guard let subpath, subpath.hasPrefix("#") else { return nil }
        let anchor = String(subpath.dropFirst())
        return anchor.isEmpty ? nil : anchor
    }

    /// A PDF card's or embed's page: `page=N` (N ≥ 1).
    package static func page(_ anchor: String?) -> Int? {
        guard let anchor, anchor.lowercased().hasPrefix("page="), let page = Int(anchor.dropFirst(5)), page >= 1 else { return nil }
        return page
    }

    /// The page's object for `canvas` at `path`; `read` gives a note's text.
    package static func object(
        path: String, canvas: CanvasFile, index: NotesIndex, read: (String) -> String?, vaultBase: String, dark: Bool,
        colors: [String: String]
    ) -> [String: Any] {
        let folder = (path as NSString).deletingLastPathComponent
        let base = vaultBase + (folder.isEmpty ? "" : NoteReaderView.encode(folder) + "/")
        func card(_ payload: NoteRenderPayload) -> [String: Any] {
            payload.object(vaultBase: vaultBase, base: base, breaks: true, dark: dark, colors: [:])
        }
        var noteCards = 0
        var nodes: [[String: Any]] = []
        for node in canvas.nodes.prefix(nodeLimit) {
            var object: [String: Any] = [
                "id": node.id, "x": node.x, "y": node.y, "width": node.width, "height": node.height,
                "color": node.color as Any? ?? NSNull(),
            ]
            switch node.kind {
            case .text(let text):
                object["type"] = "text"
                object["card"] = card(NoteRenderPayload.make(path: path, text: text, index: index, read: read))
            case .file(let file, let subpath):
                object["type"] = "file"
                object["name"] = (file as NSString).lastPathComponent
                let anchor = Self.anchor(subpath)
                object["anchor"] = anchor as Any? ?? NSNull()
                guard let resolved = index.resolver.resolve(file, from: "") else {
                    object["kind"] = "missing"
                    break
                }
                let kind = Self.kind(of: resolved)
                object["path"] = resolved
                object["kind"] = kind
                if kind == "pdf" { object["page"] = page(anchor) as Any? ?? NSNull() }
                if kind == "drawing" {
                    // Drawn as a note draws an embedded drawing: its picture.
                    object["card"] = card(NoteRenderPayload.make(path: path, text: "![[\(resolved)]]", index: index, read: read))
                } else if kind == "note", noteCards < noteCardLimit, let full = read(resolved) {
                    noteCards += 1
                    var text = NoteSections.extract(full, anchor: anchor)
                    if text.count > noteCharacters { text = String(text.prefix(noteCharacters)) + "\n\n…" }
                    // Its links by their paths, so they mean from the canvas what they meant from the note.
                    let absolute = NoteRenderPayload.absolute(text, from: resolved, resolver: index.resolver)
                    object["card"] = card(NoteRenderPayload.make(path: path, text: absolute, index: index, read: read))
                }
            case .link(let url):
                object["type"] = "link"
                object["url"] = url
            case .group(let label, let background, let style):
                object["type"] = "group"
                object["label"] = label as Any? ?? NSNull()
                if let background, let resolved = index.resolver.resolve(background, from: ""), NoteItem.Kind(URL(fileURLWithPath: resolved)) == .image {
                    object["background"] = vaultBase + NoteReaderView.encode(resolved)
                    object["backgroundStyle"] = style ?? "cover"
                }
            }
            nodes.append(object)
        }
        let drawn = Set(nodes.compactMap { $0["id"] as? String })
        let edges: [[String: Any]] = canvas.edges.filter { drawn.contains($0.fromNode) && drawn.contains($0.toNode) }.map { edge in
            [
                "id": edge.id, "fromNode": edge.fromNode, "fromSide": edge.fromSide?.rawValue as Any? ?? NSNull(), "fromEnd": edge.fromEnd.rawValue,
                "toNode": edge.toNode, "toSide": edge.toSide?.rawValue as Any? ?? NSNull(), "toEnd": edge.toEnd.rawValue,
                "color": edge.color as Any? ?? NSNull(), "label": edge.label as Any? ?? NSNull(),
            ]
        }
        return [
            "path": path, "vault": vaultBase, "base": base, "dark": dark, "colors": colors, "breaks": true,
            "nodes": nodes, "edges": edges, "truncated": max(0, canvas.nodes.count - nodeLimit),
        ]
    }

    package static func json(_ object: [String: Any]) -> String {
        let data = (try? JSONSerialization.data(withJSONObject: object, options: [.sortedKeys])) ?? Data("{}".utf8)
        return String(decoding: data, as: UTF8.self)
    }
}
