import Foundation

/// How a person left a kind's list (K8S-U5): its sort, wide or not, and
/// the columns they hid — kept a kind each, so Pods sorted by CPU are
/// still sorted so after a look at Deployments, and kept across launches
/// (`AppEnvironment.defaults`, `KubeListLayouts.key`; never in a unit
/// test, which reads and writes none). Columns go by the list's own ids:
/// a server column's is its place in the kind's Table (`c3`), the same
/// for a kind on every cluster that serves it; the page's own have names
/// (`namespace`, the usage columns). Pure.
package struct KubeListLayout: Codable, Equatable, Sendable {
    /// The column sorted by; nil: by namespace, then name.
    package var sortColumn: String?
    package var ascending = true
    /// `w`'s: every column, `-o wide`'s too.
    package var wide = false
    /// The columns taken out by the header's menu.
    package var hidden: [String] = []

    package init(sortColumn: String? = nil, ascending: Bool = true, wide: Bool = false, hidden: [String] = []) {
        self.sortColumn = sortColumn
        self.ascending = ascending
        self.wide = wide
        self.hidden = hidden
    }

    /// The list's way, as a person leaves a kind's list before ever
    /// changing it: kept as no entry at all.
    package var isDefault: Bool { sortColumn == nil && !wide && hidden.isEmpty }
}

/// Every kind's layout, by the kind's full name (`deployments.apps`).
package struct KubeListLayouts: Codable, Equatable, Sendable {
    package static let key = "kubernetes.page.lists.v1"
    /// The most kinds kept: the oldest change goes first past it.
    package static let limit = 200

    package var kinds: [String: KubeListLayout] = [:]
    /// The kinds in the order they were last changed, oldest first.
    package var order: [String] = []

    package init() {}

    package func layout(of kind: String) -> KubeListLayout { kinds[kind] ?? KubeListLayout() }

    /// `layout` kept for `kind` — a default one forgotten —, the oldest
    /// past `limit` dropped. True when anything changed.
    @discardableResult
    package mutating func set(_ layout: KubeListLayout, for kind: String) -> Bool {
        guard kinds[kind] ?? KubeListLayout() != layout else { return false }
        order.removeAll { $0 == kind }
        if layout.isDefault {
            kinds[kind] = nil
        } else {
            kinds[kind] = layout
            order.append(kind)
        }
        while order.count > Self.limit {
            kinds[order.removeFirst()] = nil
        }
        return true
    }

    package static func load(_ defaults: UserDefaults) -> KubeListLayouts {
        guard let data = defaults.data(forKey: key), let layouts = try? JSONDecoder().decode(KubeListLayouts.self, from: data) else { return KubeListLayouts() }
        return layouts
    }

    package func save(_ defaults: UserDefaults) {
        guard let data = try? JSONEncoder().encode(self) else { return }
        defaults.set(data, forKey: Self.key)
    }
}
