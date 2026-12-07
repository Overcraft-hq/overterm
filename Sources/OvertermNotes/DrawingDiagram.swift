import Foundation

/// A diagram of something Overterm already holds — a compose stack's
/// services (NOTE-N9) — laid out as Excalidraw's element skeletons for
/// `DrawingConverter`: boxes in layers, what depends on something above
/// what it depends on, an arrow each, each box linked to where it comes
/// from. Every word through `Secrets` first: the file goes into a vault
/// that syncs. Pure.
package struct DrawingDiagram: Equatable, Sendable {
    package struct Node: Equatable, Sendable {
        package var id: String
        /// Its first line is its name; the rest, smaller facts.
        package var lines: [String]
        /// Where it comes from: a checkout's `path:line`, a note, a URL.
        package var link: String?

        package init(id: String, lines: [String], link: String? = nil) {
            self.id = id
            self.lines = lines
            self.link = link
        }
    }

    package struct Edge: Equatable, Sendable {
        package var from: String
        package var to: String
        package var label: String?

        package init(from: String, to: String, label: String? = nil) {
            self.from = from
            self.to = to
            self.label = label
        }
    }

    package var title: String
    package var nodes: [Node]
    package var edges: [Edge]

    package init(title: String, nodes: [Node], edges: [Edge]) {
        self.title = title
        self.nodes = nodes
        self.edges = edges.filter { edge in edge.from != edge.to && nodes.contains { $0.id == edge.from } && nodes.contains { $0.id == edge.to } }
    }

    package static let boxWidth = 240.0
    package static let lineHeight = 22.0
    package static let columnGap = 60.0
    package static let rowGap = 110.0
    /// At most this many boxes: a stack bigger than that isn't a picture.
    package static let maxNodes = 60

    /// Each node's layer: 0 for one that depends on nothing drawn, else one
    /// past the deepest it depends on — a cycle cut where it closes.
    package func layers() -> [String: Int] {
        var layer: [String: Int] = [:]
        var visiting: Set<String> = []
        func depth(_ id: String) -> Int {
            if let known = layer[id] { return known }
            guard !visiting.contains(id) else { return 0 }
            visiting.insert(id)
            let below = edges.filter { $0.from == id }.map { depth($0.to) + 1 }.max() ?? 0
            visiting.remove(id)
            layer[id] = below
            return below
        }
        for node in nodes { _ = depth(node.id) }
        return layer
    }

    /// Where each box goes: layers as rows, the deepest at the top, each
    /// row in the nodes' order and centred on the widest.
    package func frames() -> [String: (x: Double, y: Double, width: Double, height: Double)] {
        let shown = Array(nodes.prefix(Self.maxNodes))
        let layer = layers()
        let top = shown.map { layer[$0.id] ?? 0 }.max() ?? 0
        var rows: [[Node]] = Array(repeating: [], count: top + 1)
        for node in shown { rows[top - (layer[node.id] ?? 0)].append(node) }
        let widest = rows.map(\.count).max() ?? 0
        var frames: [String: (x: Double, y: Double, width: Double, height: Double)] = [:]
        var y = 80.0
        for row in rows where !row.isEmpty {
            let tallest = row.map { height(of: $0) }.max() ?? 60
            let offset = Double(widest - row.count) * (Self.boxWidth + Self.columnGap) / 2
            for (index, node) in row.enumerated() {
                frames[node.id] = (offset + Double(index) * (Self.boxWidth + Self.columnGap), y, Self.boxWidth, height(of: node))
            }
            y += tallest + Self.rowGap
        }
        return frames
    }

    private func height(of node: Node) -> Double { 24 + Double(max(1, node.lines.count)) * Self.lineHeight }

    /// Excalidraw's element skeletons: the title, a box a node — its
    /// lines its label, its link kept — and an arrow an edge, bound to both.
    package func skeletons() -> [[String: Any]] {
        let frames = frames()
        var elements: [[String: Any]] = [
            ["type": "text", "x": 0.0, "y": 0.0, "text": title, "fontSize": 28]
        ]
        for node in nodes {
            guard let frame = frames[node.id] else { continue }
            var box: [String: Any] = [
                "type": "rectangle", "id": node.id, "x": frame.x, "y": frame.y, "width": frame.width, "height": frame.height,
                "label": ["text": node.lines.joined(separator: "\n"), "fontSize": 16] as [String: Any], "roundness": ["type": 3],
            ]
            if let link = node.link { box["link"] = link }
            elements.append(box)
        }
        for (index, edge) in edges.enumerated() {
            guard let from = frames[edge.from], let to = frames[edge.to] else { continue }
            let start = (x: from.x + from.width / 2, y: from.y + from.height)
            let end = (x: to.x + to.width / 2, y: to.y)
            var arrow: [String: Any] = [
                "type": "arrow", "id": "edge-\(index)", "x": start.x, "y": start.y, "width": end.x - start.x, "height": end.y - start.y,
                "start": ["id": edge.from], "end": ["id": edge.to],
            ]
            if let label = edge.label { arrow["label"] = ["text": label] }
            elements.append(arrow)
        }
        return elements
    }

    /// Every word masked as agents' briefs are: names and images can carry tokens.
    package func masked() -> DrawingDiagram {
        func mask(_ text: String) -> String { NoteAddition.masked(Secrets.maskTokens(in: text).text) }
        return DrawingDiagram(
            title: mask(title),
            nodes: nodes.map { Node(id: $0.id, lines: $0.lines.map(mask), link: $0.link.map(mask)) },
            edges: edges.map { Edge(from: $0.from, to: $0.to, label: $0.label.map(mask)) })
    }
}
