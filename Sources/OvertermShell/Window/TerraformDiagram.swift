import Foundation

/// A Terraform plan's changes as a diagram (NOTE-N9): each resource it
/// changes a box saying what happens to it, an arrow to each changed
/// resource its configuration reads (`TerraformPlan.references`). From the
/// masked model the pane holds, masked again on the way out. Pure.
package enum TerraformDiagram {
    package static func diagram(_ plan: TerraformPlan, root: String, workspace: String) -> DrawingDiagram {
        let changes = plan.resourceChanges.filter { $0.action != .noop && $0.action != .read }.prefix(DrawingDiagram.maxNodes)
        var byConfig: [String: [String]] = [:]
        for change in changes { byConfig[configAddress(change.address), default: []].append(change.address) }
        let nodes = changes.map { change -> DrawingDiagram.Node in
            var said = change.action.rawValue
            if change.isMove, let previous = change.previousAddress { said += " · moved from " + previous }
            if change.isImport { said += " · imported" }
            return DrawingDiagram.Node(id: change.address, lines: [change.address, said])
        }
        var edges: [DrawingDiagram.Edge] = []
        var seen: Set<String> = []
        for change in changes {
            let config = configAddress(change.address)
            let prefix = modulePrefix(of: config)
            for reference in (plan.references[config] ?? [:]).values.flatMap({ $0 }) {
                let target = prefix.isEmpty ? reference : prefix + "." + reference
                for (address, ids) in byConfig where target == address || target.hasPrefix(address + ".") || target.hasPrefix(address + "[") {
                    for id in ids where id != change.address && seen.insert(change.address + "→" + id).inserted {
                        edges.append(DrawingDiagram.Edge(from: change.address, to: id))
                    }
                }
            }
        }
        let place = root == "." || root.isEmpty ? "" : " " + root
        return DrawingDiagram(title: "Terraform plan\(place) @\(workspace)", nodes: Array(nodes), edges: edges.sorted { ($0.from, $0.to) < ($1.from, $1.to) })
    }

    /// An instance's address as its configuration names it: no `[0]`, no `["a"]`.
    package static func configAddress(_ address: String) -> String {
        address.replacingOccurrences(of: #"\[[^\]]*\]"#, with: "", options: .regularExpression)
    }

    /// `module.a.module.b` of `module.a.module.b.aws_x.y`; empty at the root.
    package static func modulePrefix(of config: String) -> String {
        let parts = config.split(separator: ".").map(String.init)
        var index = 0
        while index + 1 < parts.count, parts[index] == "module" { index += 2 }
        return parts.prefix(index).joined(separator: ".")
    }
}
