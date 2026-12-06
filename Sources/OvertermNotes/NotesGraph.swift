import CoreGraphics
import Foundation

/// The vault as Obsidian's graph draws it: notes as dots, links as lines,
/// laid out by force — linked notes pull together, every two push apart.
/// Pure and deterministic: the same vault lays out the same way.
package struct NotesGraph: Equatable, Sendable {
    package struct Node: Equatable, Sendable {
        /// The note's path in the vault — or, for a note not written yet,
        /// the name its links give it.
        package var path: String
        package var degree: Int
        package var position: CGPoint
        /// Linked to, not written yet (`NotesIndex.unresolved`).
        package var unwritten = false

        /// As the graph names it: the file's name without `.md`, or the
        /// name the links give a note not written yet.
        package var name: String {
            unwritten ? path : ((path as NSString).lastPathComponent as NSString).deletingPathExtension
        }

        /// The vault's top-level folder it is in; "" at the top, and for a
        /// note not written yet.
        package var folder: String {
            guard !unwritten else { return "" }
            let parts = path.split(separator: "/")
            return parts.count > 1 ? String(parts[0]) : ""
        }
    }

    package var nodes: [Node]
    /// Pairs of node indices.
    package var edges: [[Int]]

    /// Every note, or the notes within `depth` links of `center`; with
    /// `unwritten`, the notes links name that aren't written yet too, as
    /// Obsidian's "Existing files only" switched off shows them.
    package static func make(
        from index: NotesIndex, center: String? = nil, depth: Int = 1, orphans: Bool = true, unwritten: Bool = false
    ) -> NotesGraph {
        var neighbours: [String: Set<String>] = [:]
        for path in index.paths {
            for link in index.document(path)?.links ?? [] {
                guard let target = index.resolve(link, from: path), target != path, index.notes[target] != nil else { continue }
                neighbours[path, default: []].insert(target)
                neighbours[target, default: []].insert(path)
            }
        }
        // A note not written yet is keyed apart from every path: a path never starts with this.
        let mark = "\u{1}"
        if unwritten {
            for (target, links) in index.unresolved where !target.isEmpty {
                for link in links {
                    neighbours[mark + target, default: []].insert(link.source)
                    neighbours[link.source, default: []].insert(mark + target)
                }
            }
        }
        var paths: [String]
        if let center {
            var kept: Set<String> = [center]
            var frontier: Set<String> = [center]
            for _ in 0..<max(1, depth) {
                frontier = Set(frontier.flatMap { neighbours[$0] ?? [] }).subtracting(kept)
                kept.formUnion(frontier)
            }
            paths = kept.sorted()
        } else {
            paths = index.paths.filter { orphans || !(neighbours[$0]?.isEmpty ?? true) }
            if unwritten { paths += index.unresolved.keys.filter { !$0.isEmpty }.sorted().map { mark + $0 } }
        }
        let position = Dictionary(uniqueKeysWithValues: paths.enumerated().map { ($1, $0) })
        var edges: [[Int]] = []
        for (a, path) in paths.enumerated() {
            // Sorted: a set's order changes run to run, and the layout with it.
            for other in (neighbours[path] ?? []).sorted() {
                if let b = position[other], a < b { edges.append([a, b]) }
            }
        }
        // A spiral to start from: spread, and the same every time.
        let nodes = paths.enumerated().map { i, path in
            let angle = Double(i) * 2.399963  // the golden angle
            let radius = 12 * sqrt(Double(i) + 1)
            let isUnwritten = path.hasPrefix(mark)
            return Node(
                path: isUnwritten ? String(path.dropFirst()) : path, degree: neighbours[path]?.count ?? 0,
                position: CGPoint(x: radius * cos(angle), y: radius * sin(angle)), unwritten: isUnwritten)
        }
        var graph = NotesGraph(nodes: nodes, edges: edges)
        graph.layout()
        return graph
    }

    /// Fruchterman–Reingold, its steps fewer as the graph grows (each is
    /// every pair).
    package mutating func layout() {
        let n = nodes.count
        guard n > 1 else {
            if n == 1 { nodes[0].position = .zero }
            return
        }
        let ideal = 46.0
        let steps = max(n > 3000 ? 12 : 40, min(400, 30_000_000 / (n * n)))
        var temperature = 60.0
        var x = nodes.map { Double($0.position.x) }
        var y = nodes.map { Double($0.position.y) }
        var dx = [Double](repeating: 0, count: n)
        var dy = [Double](repeating: 0, count: n)
        for _ in 0..<steps {
            // A layout superseded (another note, another depth) stops here.
            if Task.isCancelled { return }
            for i in 0..<n {
                dx[i] = 0
                dy[i] = 0
            }
            for i in 0..<n {
                for j in (i + 1)..<n {
                    let ddx = x[i] - x[j]
                    let ddy = y[i] - y[j]
                    let distance2 = max(ddx * ddx + ddy * ddy, 0.01)
                    let force = ideal * ideal / distance2
                    dx[i] += ddx * force
                    dy[i] += ddy * force
                    dx[j] -= ddx * force
                    dy[j] -= ddy * force
                }
            }
            for edge in edges {
                let (a, b) = (edge[0], edge[1])
                let ddx = x[a] - x[b]
                let ddy = y[a] - y[b]
                let distance = max(sqrt(ddx * ddx + ddy * ddy), 0.01)
                let force = distance / ideal
                dx[a] -= ddx * force
                dy[a] -= ddy * force
                dx[b] += ddx * force
                dy[b] += ddy * force
            }
            for i in 0..<n {
                // A pull to the middle, so the unlinked don't drift away.
                dx[i] -= x[i] * 0.08
                dy[i] -= y[i] * 0.08
                let length = max(sqrt(dx[i] * dx[i] + dy[i] * dy[i]), 0.01)
                let step = min(length, temperature)
                x[i] += dx[i] / length * step
                y[i] += dy[i] / length * step
            }
            temperature = max(1, temperature * 0.97)
        }
        for i in 0..<n { nodes[i].position = CGPoint(x: x[i], y: y[i]) }
    }

    /// The nodes whose name holds `query` (case and accents aside): a name
    /// starting with it first, then the most linked. Pure (NOTE-U9).
    package func matches(_ query: String) -> [Int] {
        let query = query.trimmingCharacters(in: .whitespaces)
        guard !query.isEmpty else { return [] }
        let options: String.CompareOptions = [.caseInsensitive, .diacriticInsensitive]
        return nodes.indices.compactMap { i -> (Int, Bool)? in
            let name = nodes[i].name
            guard name.range(of: query, options: options) != nil else { return nil }
            return (i, name.range(of: query, options: options.union(.anchored)) != nil)
        }
        .sorted { a, b in
            if a.1 != b.1 { return a.1 }
            if nodes[a.0].degree != nodes[b.0].degree { return nodes[a.0].degree > nodes[b.0].degree }
            return nodes[a.0].path < nodes[b.0].path
        }
        .map(\.0)
    }

    /// The top-level folders the legend names, the fullest first — at most
    /// `limit`; a node in any other is coloured as "Other". The top of the
    /// vault is not among them: its notes keep the text's colour.
    package func folders(limit: Int = 7) -> [String] {
        var counts: [String: Int] = [:]
        for node in nodes where !node.folder.isEmpty { counts[node.folder, default: 0] += 1 }
        return counts.sorted { $0.value != $1.value ? $0.value > $1.value : $0.key.localizedStandardCompare($1.key) == .orderedAscending }
            .prefix(limit).map(\.key)
    }

    /// The point the nodes at `indices` gather round, in the layout's space.
    package func centre(of indices: [Int]) -> CGPoint? {
        let points = indices.filter { nodes.indices.contains($0) }.map { nodes[$0].position }
        guard !points.isEmpty else { return nil }
        return CGPoint(x: points.map(\.x).reduce(0, +) / CGFloat(points.count), y: points.map(\.y).reduce(0, +) / CGFloat(points.count))
    }

    /// The nodes VoiceOver offers, one element each: the note open first,
    /// then what the filter finds, then the most linked — at most `limit`,
    /// so a vault of thousands is not thousands of elements.
    package func spoken(current: String?, matches: [Int], limit: Int = 200) -> [Int] {
        var seen = Set<Int>()
        var order: [Int] = []
        func add(_ i: Int) { if order.count < limit, seen.insert(i).inserted { order.append(i) } }
        if let current, let at = nodes.firstIndex(where: { !$0.unwritten && $0.path == current }) { add(at) }
        matches.forEach(add)
        nodes.indices.sorted { nodes[$0].degree != nodes[$1].degree ? nodes[$0].degree > nodes[$1].degree : $0 < $1 }.forEach(add)
        return order
    }

    /// What VoiceOver says of a node: its name, folder, how many it links,
    /// and a note not written yet said so.
    package func accessibilityLabel(_ i: Int) -> String {
        let node = nodes[i]
        let links = "\(node.degree) link\(node.degree == 1 ? "" : "s")"
        if node.unwritten { return "\(node.name), not written yet, \(links)" }
        return node.folder.isEmpty ? "\(node.name), \(links)" : "\(node.name), in \(node.folder), \(links)"
    }

    /// The box around every node.
    package var bounds: CGRect {
        guard let first = nodes.first else { return .zero }
        var box = CGRect(origin: first.position, size: .zero)
        for node in nodes { box = box.union(CGRect(origin: node.position, size: .zero)) }
        return box
    }
}
