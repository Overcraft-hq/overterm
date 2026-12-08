import SwiftUI

/// A compose project's services as a graph (DOCK-N8): a node a service,
/// an edge each `depends_on`, the services nothing waits on to the right
/// of those they wait for; each node its state and published ports. Only
/// for finding one's way: most stacks are a handful of services. Pure.
package struct ComposeGraph: Equatable, Sendable {
    package struct Node: Equatable, Identifiable, Sendable {
        package var name: String
        /// Its column: 0 for a service that waits for nothing, else one
        /// past the furthest of those it waits for.
        package var layer: Int
        /// Its place in the column, by name.
        package var row: Int
        package var kind: StatusDotKind
        package var word: String
        /// `8080→80`, as published now or as the files say.
        package var ports: [String]
        package var id: String { name }
    }

    package struct Edge: Equatable, Hashable, Sendable {
        /// The service that waits…
        package var from: String
        /// …for this one.
        package var to: String
    }

    package var nodes: [Node]
    package var edges: [Edge]

    package var layers: Int { (nodes.map(\.layer).max() ?? -1) + 1 }
    package var rows: Int { (Dictionary(grouping: nodes, by: \.layer).values.map(\.count).max() ?? 0) }

    package static func of(_ project: ComposeProject, remoteHost: String? = nil) -> ComposeGraph {
        let names = Set(project.services.map(\.name))
        let waits = Dictionary(project.services.map { ($0.name, $0.dependsOn.filter { names.contains($0) }) }, uniquingKeysWith: { a, _ in a })
        var layer: [String: Int] = [:]
        // Depth by the longest chain below; a cycle (Compose refuses one,
        // a label can still say it) is cut where it closes.
        func depth(_ name: String, _ visiting: Set<String>) -> Int {
            if let known = layer[name] { return known }
            guard !visiting.contains(name) else { return 0 }
            let below = (waits[name] ?? []).map { depth($0, visiting.union([name])) + 1 }.max() ?? 0
            layer[name] = below
            return below
        }
        for service in project.services { _ = depth(service.name, []) }
        var nodes: [Node] = []
        for (column, members) in Dictionary(grouping: project.services, by: { layer[$0.name] ?? 0 }) {
            for (row, service) in members.sorted(by: { $0.name < $1.name }).enumerated() {
                let state = status(service, planned: project.planned)
                nodes.append(
                    Node(name: service.name, layer: column, row: row, kind: state.kind, word: state.word, ports: ports(of: service, remoteHost: remoteHost)))
            }
        }
        nodes.sort { ($0.layer, $0.row) < ($1.layer, $1.row) }
        let edges = project.services.flatMap { service in (waits[service.name] ?? []).map { Edge(from: service.name, to: $0) } }
        return ComposeGraph(nodes: nodes, edges: edges.sorted { ($0.from, $0.to) < ($1.from, $1.to) })
    }

    /// The service's containers together, one-offs left out: any failed
    /// is red, all running green, some or on the way orange, else grey.
    package static func status(_ service: ComposeService, planned: Bool) -> (kind: StatusDotKind, word: String) {
        if planned { return (.idle, "Not created") }
        let states: [(kind: StatusDotKind, word: String)] = service.containers.filter { !$0.isOneOff }.map { DockerStatusStyle.status($0) }
        if let failed = states.first(where: { $0.kind == .failed }) { return failed }
        if states.isEmpty { return (.idle, "No container") }
        if states.allSatisfy({ $0.kind == .good }) { return (.good, "Running") }
        if states.contains(where: { $0.kind == .good }) { return (.pending, "Partly running") }
        if let pending = states.first(where: { $0.kind == .pending }) { return pending }
        return (.idle, "Stopped")
    }

    /// What it publishes: its containers' ports while there are any, else
    /// what its files say.
    package static func ports(of service: ComposeService, remoteHost: String? = nil) -> [String] {
        let live = service.containers.flatMap { PublishedPort.of($0.Ports ?? [], remoteHost: remoteHost) }
        var said: [String] = []
        if !live.isEmpty {
            for port in Set(live).sorted() {
                let text = "\(port.hostPort)→\(port.containerPort)" + (port.proto == "tcp" ? "" : "/\(port.proto)")
                if !said.contains(text) { said.append(text) }
            }
            return said
        }
        for port in service.spec?.ports ?? [] where port.published != nil {
            if !said.contains(port.label) { said.append(port.label) }
        }
        return said
    }
}

/// The Graph tab: the nodes in columns, the edges drawn under them; a node
/// pressed opens its service's first container.
package struct ComposeGraphView: View {
    package let project: ComposeProject
    package let graph: ComposeGraph
    @ObservedObject package var theme: ChromeTheme
    /// A service's container pressed: its detail.
    package let pick: (ContainerSummary) -> Void

    private static let width: CGFloat = 170
    private static let height: CGFloat = 54
    private static let columnGap: CGFloat = 64
    private static let rowGap: CGFloat = 16
    private static let margin: CGFloat = 16

    package var body: some View {
        if graph.nodes.isEmpty {
            Text("No services.").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3).frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ScrollView([.horizontal, .vertical]) {
                ZStack(alignment: .topLeading) {
                    Canvas { context, _ in
                        for edge in graph.edges {
                            guard let from = center(edge.from), let to = center(edge.to) else { continue }
                            // From the waiting service's left side to its
                            // dependency's right, an arrowhead there.
                            let start = CGPoint(x: from.x - Self.width / 2, y: from.y)
                            let end = CGPoint(x: to.x + Self.width / 2, y: to.y)
                            var path = Path()
                            path.move(to: start)
                            let bend = max(24, abs(start.x - end.x) / 2)
                            path.addCurve(to: end, control1: CGPoint(x: start.x - bend, y: start.y), control2: CGPoint(x: end.x + bend, y: end.y))
                            context.stroke(path, with: .color(theme.text3), lineWidth: 1.2)
                            var head = Path()
                            head.move(to: end)
                            head.addLine(to: CGPoint(x: end.x + 7, y: end.y - 4))
                            head.addLine(to: CGPoint(x: end.x + 7, y: end.y + 4))
                            head.closeSubpath()
                            context.fill(head, with: .color(theme.text3))
                        }
                    }
                    .frame(width: size.width, height: size.height)
                    ForEach(graph.nodes) { node in
                        nodeView(node)
                            .frame(width: Self.width, height: Self.height)
                            .position(center(node.name) ?? .zero)
                    }
                }
                .frame(width: size.width, height: size.height, alignment: .topLeading)
            }
            .accessibilityIdentifier("docker.project.graph")
        }
    }

    private var size: CGSize {
        CGSize(
            width: Self.margin * 2 + CGFloat(graph.layers) * Self.width + CGFloat(max(0, graph.layers - 1)) * Self.columnGap,
            height: Self.margin * 2 + CGFloat(graph.rows) * Self.height + CGFloat(max(0, graph.rows - 1)) * Self.rowGap)
    }

    private func center(_ name: String) -> CGPoint? {
        guard let node = graph.nodes.first(where: { $0.name == name }) else { return nil }
        return CGPoint(
            x: Self.margin + CGFloat(node.layer) * (Self.width + Self.columnGap) + Self.width / 2,
            y: Self.margin + CGFloat(node.row) * (Self.height + Self.rowGap) + Self.height / 2)
    }

    private func nodeView(_ node: ComposeGraph.Node) -> some View {
        let container = project.services.first { $0.name == node.name }?.containers.first { !$0.isOneOff }
        return Button {
            if let container { pick(container) }
        } label: {
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 6) {
                    DockerStatusDot((node.kind, node.word), idle: theme.text3)
                    Text(verbatim: node.name).font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text).lineLimit(1)
                        .truncationMode(.middle)
                    Spacer(minLength: 0)
                }
                Text(verbatim: node.ports.isEmpty ? node.word : node.ports.joined(separator: ", "))
                    .font(.system(size: ChromeMetrics.text(10.5), design: .monospaced)).foregroundStyle(theme.text2).lineLimit(1).truncationMode(.tail)
            }
            .padding(.horizontal, 10)
            .frame(width: Self.width, height: Self.height, alignment: .leading)
            .background(RoundedRectangle(cornerRadius: 8).fill(theme.selected.opacity(0.35)))
            .overlay(RoundedRectangle(cornerRadius: 8).stroke(DockerStatusStyle.color(node.kind, idle: theme.border), lineWidth: 1))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(container == nil)
        .help(Text(verbatim: node.name + " — " + node.word + (node.ports.isEmpty ? "" : " — " + node.ports.joined(separator: ", "))))
        .accessibilityLabel(Text(verbatim: node.name + ", " + node.word))
        .accessibilityIdentifier("docker.graph." + node.name)
    }
}
