import Foundation

/// A Kubernetes object's tree as a diagram (NOTE-N9): what the detail's
/// Tree tab already read — the owner chain down to containers and what it
/// uses, selects or routes to — a box each with its health, an arrow from
/// each to what it reaches, saying how. Pure.
package enum KubeDiagram {
    package static func diagram(_ tree: KubeTree) -> DrawingDiagram {
        var nodes: [DrawingDiagram.Node] = []
        var edges: [DrawingDiagram.Edge] = []
        func walk(_ node: KubeTreeNode, parent: String?) {
            guard nodes.count < DrawingDiagram.maxNodes else { return }
            let id = "k\(nodes.count)"
            let place = node.namespace.map { " · " + $0 } ?? ""
            nodes.append(DrawingDiagram.Node(id: id, lines: ["\(node.kind) \(node.name)", (node.status ?? node.health.word) + place]))
            if let parent { edges.append(DrawingDiagram.Edge(from: parent, to: id, label: node.how ?? label(of: node.relation))) }
            for child in node.children { walk(child, parent: id) }
        }
        walk(tree.root, parent: nil)
        return DrawingDiagram(title: "Kubernetes: \(tree.root.kind) \(tree.root.name)", nodes: nodes, edges: edges)
    }

    private static func label(of relation: KubeTreeNode.Relation) -> String? {
        switch relation {
        case .root, .owns, .container: nil
        default: relation.rawValue
        }
    }
}
