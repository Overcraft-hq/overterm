import Foundation

/// "All Pinned" (K8S-G9; docs/design/kubernetes/analysis.md, decision 17's
/// "later"): one kind's rows across the pinned contexts in one list, with
/// a Context column — "how is this Deployment in every cluster of mine".
/// Read-only: no verb acts on a row here; ↩ shows the row's context on
/// the page with its detail open. Pure.
///
/// Each context's rows are one page of Table rows (`limit`) a namespace
/// read, in the namespace the page would show that context in — never a
/// watch, never the whole object.
package enum KubeAllPinned {
    /// Each list's bound: one page, never more.
    package static let limit = 500
    /// The Context column's id (the server's columns go by their names).
    package static let contextColumn = "_context"
    package static let namespaceColumn = "_namespace"

    /// One context's rows, or why there are none.
    package enum State: Equatable, Sendable {
        case waiting
        case read(KubeTable, at: Date)
        case notRead(String)
    }

    /// One pinned context's part of the list.
    package struct Source: Equatable, Sendable, Identifiable {
        package var context: String
        package var displayName: String
        package var production: Bool
        package var scope: KubeScope
        package var state: State

        package var id: String { context }

        package init(context: String, displayName: String, production: Bool, scope: KubeScope, state: State) {
            self.context = context
            self.displayName = displayName
            self.production = production
            self.scope = scope
            self.state = state
        }

        package var table: KubeTable? {
            if case .read(let table, _) = state { return table }
            return nil
        }

        /// The chip's words: its rows, or why none.
        package var said: String {
            switch state {
            case .waiting: return "\(displayName): reading…"
            case .notRead(let why): return "\(displayName): \(why)"
            case .read(let table, _):
                let cut = table.continueToken != nil ? " (first \(KubeAllPinned.limit))" : ""
                return "\(displayName): \(table.rows.count)\(cut)"
            }
        }
    }

    /// A row of the merged list: one context's row, with the columns its
    /// own server sent.
    package struct Row: ResourceTableRow, Sendable {
        package var context: String
        package var production: Bool
        package var row: KubeRow
        package var columns: [KubeColumn]

        package var id: String { Self.id(context: context, row.id) }
        package var height: CGFloat { KubeListCells.rowHeight }

        package static func id(context: String, _ row: KubeRowID) -> String { "\(context)\u{1F}\(row.description)" }

        /// A cell by its column's id: the context, the namespace, or the
        /// server's column of that name — empty where this context's server
        /// has no such column.
        package func text(_ column: String) -> String {
            switch column {
            case KubeAllPinned.contextColumn: context
            case KubeAllPinned.namespaceColumn: row.id.namespace ?? ""
            default: row.cell(column, in: columns)?.text ?? ""
            }
        }
    }

    /// The kind as `discovery` serves it (by group and resource), else as
    /// the page's context serves it.
    package static func kind(_ kind: KubeResourceKind, in discovery: KubeDiscovery?) -> KubeResourceKind {
        discovery?.kinds.first { $0.group == kind.group && $0.resource == kind.resource } ?? kind
    }

    /// One list's GET: one page of Table rows — the metadata across every
    /// namespace, where a row's namespace is.
    package static func path(_ kind: KubeResourceKind, scope: KubeScope) -> String {
        KubePath.query(
            kind.path(namespace: scope.namespace(for: kind)), [("limit", String(limit)), ("includeObject", KubeClient.includeObject(kind, scope))])
    }

    /// The list's columns: Context, the Namespace for a namespaced kind,
    /// then the server's — as the first context read sent them, the
    /// others' columns of the same name lined up under them (`-o wide`'s
    /// with `wide`).
    package static func columns(_ sources: [Source], namespaced: Bool, wide: Bool) -> [KubeColumn] {
        var columns = [KubeColumn(name: contextColumn)]
        if namespaced { columns.append(KubeColumn(name: namespaceColumn)) }
        var seen = Set<String>()
        for source in sources {
            guard let table = source.table, !table.columns.isEmpty else { continue }
            for column in wide ? table.columns : table.defaultColumns where seen.insert(column.name.lowercased()).inserted {
                columns.append(column)
            }
            break
        }
        return columns
    }

    /// Every context's rows in the pinned order, those whose words hold
    /// every word of `filter` (any case).
    package static func rows(_ sources: [Source], filter: String = "") -> [Row] {
        let words = filter.split(whereSeparator: \.isWhitespace).map { $0.lowercased() }
        var rows: [Row] = []
        for source in sources {
            guard let table = source.table else { continue }
            for row in table.rows {
                let merged = Row(context: source.context, production: source.production, row: row, columns: table.columns)
                if !words.isEmpty {
                    let text = ([source.context, source.displayName, row.id.description] + row.cells.map(\.text)).joined(separator: " ").lowercased()
                    guard words.allSatisfy(text.contains) else { continue }
                }
                rows.append(merged)
            }
        }
        return rows
    }

    /// The rows in `sort`'s order: numbers as numbers, the rest as text.
    package static func sorted(_ rows: [Row], by sort: ResourceSort?) -> [Row] {
        guard let sort else { return rows }
        return sort.sorted(rows) { row -> String? in
            let text = row.text(sort.column)
            guard !text.isEmpty else { return nil }
            if let number = Double(text) { return String(format: "%020.4f", number) }
            return text.lowercased()
        }
    }

    /// What the header says: the rows and the contexts they came from.
    package static func summary(_ sources: [Source], shown: Int) -> String {
        let read = sources.filter { $0.table != nil }.count
        let contexts = sources.count == 1 ? "1 pinned context" : "\(sources.count) pinned contexts"
        return "\(shown) across \(contexts)" + (read < sources.count ? " (\(read) read)" : "") + " · read-only"
    }
}

/// The merged list's reads, a page's (each window shows its own kind):
/// while it shows, each pinned context's rows of the kind, one page a
/// namespace, through its proxy in a spare slot (`KubernetesModel.spareClient`:
/// never a browser sign-in, never a proxy closed for it — "no free
/// connection" said instead), one context after another, again every
/// `interval`. Hidden, nothing is read and nothing kept.
@MainActor
package final class KubeAllPinnedSession: ObservableObject {
    @Published package private(set) var sources: [KubeAllPinned.Source] = []
    /// The kind shown: the page's, as its context serves it.
    @Published package private(set) var kind: KubeResourceKind?

    package var interval: Duration = .seconds(30)

    private var task: Task<Void, Never>?
    private var shown: [String] = []

    package var isReading: Bool { task != nil }

    package static let noSlot =
        "no free connection — read only in a slot nothing else needs (Settings ▸ Kubernetes ▸ Contexts connected at once)"
    package static let off = "Kubernetes is off"
    package static let gone = "not in the kubeconfig"

    /// `kind`'s rows in each of `pinned`, read now and every `interval`.
    /// `target` gives each context its client and scope; nil while
    /// Kubernetes is off.
    package func show(
        kind: KubeResourceKind, pinned: [String], contexts: KubeContextList, discovery: @escaping @MainActor (String) -> KubeDiscovery?,
        target: @escaping @MainActor (KubeContext) -> (client: KubeClient, scope: KubeScope)?
    ) {
        let key =
            [kind.fullName]
            + pinned.map { name in "\(name)\u{0}\(contexts.context(named: name).map { "\($0.server ?? "")\u{0}\($0.user)" } ?? "-")" }
        guard key != shown || task == nil else { return }
        hide()
        guard !pinned.isEmpty else { return }
        shown = key
        self.kind = kind
        sources = pinned.map { name in
            guard let context = contexts.context(named: name) else {
                return KubeAllPinned.Source(context: name, displayName: name, production: false, scope: .all, state: .notRead(Self.gone))
            }
            return KubeAllPinned.Source(
                context: name, displayName: context.displayName, production: context.isProduction, scope: target(context)?.scope ?? .all, state: .waiting)
        }
        let interval = self.interval
        task = Task { [weak self] in
            while !Task.isCancelled {
                for name in pinned {
                    guard !Task.isCancelled else { return }
                    guard let context = contexts.context(named: name) else { continue }
                    guard let (client, scope) = target(context) else {
                        self?.set(name, scope: nil, .notRead(Self.off))
                        continue
                    }
                    let served = KubeAllPinned.kind(kind, in: discovery(name))
                    let state = await Self.read(served, client: client, scope: scope)
                    guard !Task.isCancelled else { return }
                    self?.set(name, scope: scope, state)
                }
                try? await Task.sleep(for: interval)
            }
        }
    }

    /// Off screen: nothing read, nothing kept.
    package func hide() {
        task?.cancel()
        task = nil
        shown = []
        kind = nil
        if !sources.isEmpty { sources = [] }
    }

    private func set(_ name: String, scope: KubeScope?, _ state: KubeAllPinned.State) {
        guard let index = sources.firstIndex(where: { $0.context == name }) else { return }
        if let scope { sources[index].scope = scope }
        // Still waiting after a cancelled read: kept as it was.
        if state == .waiting, sources[index].state != .waiting { return }
        sources[index].state = state
    }

    /// One context's rows: a page a namespace of the scope (past the cap,
    /// across the cluster, kept to it).
    private static func read(_ kind: KubeResourceKind, client: KubeClient, scope: KubeScope) async -> KubeAllPinned.State {
        guard kind.canList else { return .notRead("\(kind.fullName) can't be listed here") }
        do {
            var whole: KubeTable?
            for namespace in scope.reads(for: kind) {
                let one: KubeScope = namespace.map { .namespace($0) } ?? .all
                let body = try await client.get(KubeAllPinned.path(kind, scope: one), accept: KubeClient.tableAccept).body
                var read = try await KubeBlocking.run { Swift.Result { try KubeTableReader.read(body, namespace: namespace, kind: kind) } }.get()
                read.rows = read.rows.filter { scope.includes($0.id.namespace) }
                if var kept = whole {
                    kept.rows += read.rows
                    kept.continueToken = kept.continueToken ?? read.continueToken
                    whole = kept
                } else {
                    whole = read
                }
            }
            return .read(whole ?? KubeTable(columns: [], rows: []), at: Date())
        } catch is CancellationError {
            return .waiting
        } catch KubeProxyProblem.noSlot {
            return .notRead(noSlot)
        } catch let error as KubeAPIError where error.status == 404 {
            return .notRead("serves no \(kind.fullName)")
        } catch {
            return .notRead(KubernetesModel.said(error))
        }
    }
}
