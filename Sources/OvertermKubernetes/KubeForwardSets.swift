import Combine
import Foundation

// MARK: A checkout's forward set (K8S-N2)

/// The forwards a checkout needs, named and kept (K8S-N2): one set a bound
/// checkout, started from the rail with one press. Each entry is what a
/// forward was asked to be — its context, namespace, target, remote port,
/// the local port it prefers, https, whether it is the Database client's —
/// never which pod, tab or pid. Kept in the support folder
/// (`KubeForwardSetStore`), keyed by the checkout's real path, never in
/// the repository. Pure.
package struct KubeForwardSet: Codable, Equatable, Sendable, Identifiable {
    package struct Entry: Codable, Equatable, Hashable, Sendable {
        package var context: String
        package var namespace: String
        package var target: KubeForwardTarget
        package var remotePort: Int
        /// The local port it asks for: taken by another worktree, it opens
        /// on a free one instead (`KubeForwardSetPlan`).
        package var localPort: Int
        package var https = false
        package var forDatabase = false

        package init(context: String, namespace: String, target: KubeForwardTarget, remotePort: Int, localPort: Int, https: Bool = false, forDatabase: Bool = false) {
            self.context = context
            self.namespace = namespace
            self.target = target
            self.remotePort = remotePort
            self.localPort = localPort
            self.https = https
            self.forDatabase = forDatabase
        }

        /// What a running forward was asked to be.
        package init(_ spec: KubeForwardSpec) {
            self.init(
                context: spec.context, namespace: spec.namespace, target: spec.target, remotePort: spec.remotePort, localPort: spec.localPort,
                https: spec.https, forDatabase: spec.forDatabase)
        }

        /// Whether `spec` forwards the same thing: context, namespace, target, remote port.
        package func matches(_ spec: KubeForwardSpec) -> Bool {
            spec.context == context && spec.namespace == namespace && spec.target == target && spec.remotePort == remotePort
        }

        /// `svc/web:80`.
        package var said: String { "\(target):\(remotePort)" }
    }

    /// The checkout's real path: the key.
    package var checkout: String
    package var name: String
    package var entries: [Entry]

    package init(checkout: String, name: String, entries: [Entry]) {
        self.checkout = checkout
        self.name = name
        self.entries = entries
    }

    package var id: String { checkout }

    /// The name a new set gets: the checkout's folder's.
    package static func defaultName(checkout: String) -> String {
        let folder = URL(fileURLWithPath: checkout).lastPathComponent
        return folder.isEmpty ? "Forwards" : "\(folder) forwards"
    }

    /// Made from the forwards running: one entry each, the same thing
    /// forwarded twice kept once, in their order.
    package static func from(_ forwards: [KubeForward], checkout: String, name: String) -> KubeForwardSet {
        var entries: [Entry] = []
        for forward in forwards where !forward.state.isStopped {
            let entry = Entry(forward.spec)
            guard !entries.contains(where: { $0.matches(forward.spec) }) else { continue }
            entries.append(entry)
        }
        return KubeForwardSet(checkout: checkout, name: name, entries: entries)
    }
}

extension KubeForwardSpec {
    /// A set's entry as a forward on `localPort`, marked `checkout`'s.
    package init(_ entry: KubeForwardSet.Entry, localPort: Int, checkout: String?, tab: UUID? = nil) {
        self.init(
            context: entry.context, namespace: entry.namespace, target: entry.target, remotePort: entry.remotePort, localPort: localPort,
            https: entry.https, forDatabase: entry.forDatabase, checkout: checkout, tab: tab)
    }
}

/// What a set's Start does, entry by entry — decided before anything
/// starts, from the forwards there are and the ports this Mac listens on.
/// Pure.
package enum KubeForwardSetPlan {
    package enum Step: Equatable {
        /// Already forwarding for this checkout (or from the page, unowned): left as it is.
        case running(KubeForwardSet.Entry, UUID)
        /// Started on `localPort` — its own, or a free one when `held`
        /// says who has its own.
        case start(KubeForwardSet.Entry, localPort: Int, held: String?)
        /// Not started, and why: its context gone, production's (asked on
        /// the page, as Start All leaves it), refused, no free port.
        case skipped(KubeForwardSet.Entry, String)

        package var entry: KubeForwardSet.Entry {
            switch self {
            case .running(let entry, _), .start(let entry, _, _), .skipped(let entry, _): entry
            }
        }

        /// The sentence the rail shows for it; nil for a plain start or one running.
        package var note: String? {
            switch self {
            case .running: nil
            case .start(let entry, let local, let held): held.map { "\(entry.localPort) is \($0) — on \(local) instead" }
            case .skipped(_, let why): why
            }
        }
    }

    /// How a context is, for a set: missing, production, refused, or fine.
    package enum ContextState: Equatable {
        case missing
        case production
        case refused(String)
        case usable
    }

    /// Each entry's step. A forward already up for this checkout (or the
    /// page's, owned by nobody) to the same thing is kept; one another
    /// worktree's set started is never shared — this checkout gets its own.
    /// A local port another forward or anything else on this Mac holds
    /// moves to a free one, saying who held it (another worktree by its
    /// folder's name); two entries of the set never get the same port.
    package static func plan(
        _ set: KubeForwardSet, forwards: [KubeForward], context: (String) -> ContextState, isBound: (Int) -> Bool,
        random: () -> Int = { Int.random(in: KubeForwardPortChoice.range) }
    ) -> [Step] {
        let live = forwards.filter { !$0.state.isStopped }
        var taken = Set(live.map(\.spec.localPort))
        var planned: [Int: KubeForwardSet.Entry] = [:]
        var steps: [Step] = []
        for entry in set.entries {
            if let up = live.first(where: { entry.matches($0.spec) && ($0.spec.checkout == set.checkout || $0.spec.checkout == nil) }) {
                steps.append(.running(entry, up.id))
                continue
            }
            switch context(entry.context) {
            case .missing:
                steps.append(.skipped(entry, "\(entry.context) is no longer in the kubeconfig"))
                continue
            case .production:
                steps.append(.skipped(entry, "\(entry.context) is production: forward it from the page, where it is asked"))
                continue
            case .refused(let why):
                steps.append(.skipped(entry, why))
                continue
            case .usable:
                break
            }
            let held = planned[entry.localPort].map { "taken by \($0.said) of this set" } ?? holder(of: entry.localPort, set: set, live: live, isBound: isBound)
            guard let local = KubeForwardPortChoice.free(preferred: entry.localPort, taken: taken, isBound: isBound, random: random) else {
                steps.append(.skipped(entry, "No free local port came up for \(entry.said)"))
                continue
            }
            taken.insert(local)
            planned[local] = entry
            steps.append(.start(entry, localPort: local, held: local == entry.localPort ? nil : held ?? "taken"))
        }
        return steps
    }

    /// Who holds `port`: another worktree's set ("held by shop-fix"), a
    /// forward of the page's, or something else on this Mac; nil when free.
    package static func holder(of port: Int, set: KubeForwardSet, live: [KubeForward], isBound: (Int) -> Bool) -> String? {
        if let forward = live.first(where: { $0.spec.localPort == port }) {
            if let checkout = forward.spec.checkout, checkout != set.checkout {
                return "held by \(URL(fileURLWithPath: checkout).lastPathComponent)"
            }
            return "held by the forward to \(forward.spec.target)"
        }
        if port < 1024 { return "under 1024" }
        return isBound(port) ? "in use on this Mac" : nil
    }
}

/// Where a running forward of a set can be offered (K8S-N2): its address
/// as a variable of the checkout's API environment, or a database's as a
/// new connection in the Database form — never written without a press,
/// the password never in it. Pure.
package enum KubeForwardSetOffer: Equatable, Sendable {
    case apiVariable(name: String, value: String)
    case database(kind: DatabaseKind, host: String, port: Int, name: String)

    package var title: String {
        switch self {
        case .apiVariable: "Add to API Environment…"
        case .database: "New Database Connection…"
        }
    }

    package var symbol: String {
        switch self {
        case .apiVariable: "paperplane"
        case .database: "cylinder"
        }
    }

    /// What a forward offers: a database's port (the remote one, or the
    /// pod's), or one the Database client opened, a connection; anything
    /// else its URL as `<target>Url` (`apiUrl`, `web8443Url` when the set
    /// forwards the target twice).
    package static func offers(for forward: KubeForward, among others: [KubeForward] = []) -> [KubeForwardSetOffer] {
        let spec = forward.spec
        let host = KubeForwardAddress.host(for: spec.address)
        if let kind = databaseKind(spec: spec, podPort: forward.podPort) {
            return [.database(kind: kind, host: host, port: spec.localPort, name: "\(spec.target.name) · \(spec.context)")]
        }
        guard let url = spec.url else { return [] }
        let twice = others.contains { $0.id != forward.id && $0.spec.target == spec.target && $0.spec.context == spec.context }
        return [.apiVariable(name: variableName(spec.target, port: twice ? spec.remotePort : nil), value: url.absoluteString)]
    }

    /// The database a port speaks, by its well-known port.
    package static func databaseKind(spec: KubeForwardSpec, podPort: Int?) -> DatabaseKind? {
        let byPort: [Int: DatabaseKind] = [
            5432: .postgres, 3306: .mysql, 6379: .redis, 27017: .mongodb, 8123: .clickhouse, 1521: .oracle, 9200: .elasticsearch, 9092: .kafka,
            7474: .neo4j, 8086: .influxdb,
        ]
        for port in [spec.remotePort, podPort].compactMap({ $0 }) {
            if let kind = byPort[port] { return kind }
        }
        return spec.forDatabase ? .postgres : nil
    }

    /// `api-gateway` → `apiGatewayUrl`; with a port, `apiGateway8080Url`.
    package static func variableName(_ target: KubeForwardTarget, port: Int?) -> String {
        let words = target.name.split(whereSeparator: { !$0.isLetter && !$0.isNumber }).map(String.init)
        var name = words.enumerated().map { index, word in index == 0 ? word.lowercased() : word.prefix(1).uppercased() + word.dropFirst().lowercased() }.joined()
        if name.isEmpty || name.first?.isNumber == true { name = "service" + name }
        return name + (port.map(String.init) ?? "") + "Url"
    }
}

// MARK: Where they are kept

/// Every checkout's set, in `Kubernetes/forward-sets.json` under the
/// support folder (an isolated run's own), 0600 — keyed by the checkout's
/// real path. Never in the repository, and nothing secret: no pod, no tab.
package enum KubeForwardSetStore {
    package static var file: URL { AppEnvironment.supportDirectory.appendingPathComponent("Kubernetes/forward-sets.json") }

    private struct Saved: Codable {
        var version = 1
        var sets: [KubeForwardSet]
    }

    package static func load(from url: URL = file) -> [String: KubeForwardSet] {
        guard let data = try? Data(contentsOf: url), let saved = try? JSONDecoder().decode(Saved.self, from: data), saved.version == 1 else { return [:] }
        return Dictionary(saved.sets.map { ($0.checkout, $0) }, uniquingKeysWith: { _, last in last })
    }

    package static func save(_ sets: [String: KubeForwardSet], to url: URL = file) {
        let fm = FileManager.default
        guard !sets.isEmpty else {
            try? fm.removeItem(at: url)
            return
        }
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        guard let data = try? encoder.encode(Saved(sets: sets.values.sorted { $0.checkout < $1.checkout })) else { return }
        try? fm.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        guard (try? data.write(to: url, options: .atomic)) != nil else { return }
        try? fm.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
    }
}

/// The app's forward sets: read once, written whole on each change; Start
/// and Stop over `KubeForwards` (K8S-N2).
@MainActor
package final class KubeForwardSets: ObservableObject {
    package static let shared = KubeForwardSets()

    @Published package private(set) var sets: [String: KubeForwardSet] = [:]
    /// What the last Start of each checkout's set said, entry by entry.
    @Published package private(set) var notes: [String: [String]] = [:]
    private let file: URL?

    /// `file` nil keeps nothing on disk — a test's. Read once, here.
    package init(file: URL? = KubeForwardSetStore.file) {
        self.file = file
        if let file { sets = KubeForwardSetStore.load(from: file) }
    }

    package func set(for checkout: String) -> KubeForwardSet? {
        return sets[checkout]
    }

    /// Kept, replacing the checkout's set.
    package func save(_ set: KubeForwardSet) {
        sets[set.checkout] = set
        persist()
    }

    package func rename(_ checkout: String, to name: String) {
        let name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty, var set = set(for: checkout), set.name != name else { return }
        set.name = name
        save(set)
    }

    package func remove(_ checkout: String) {
        guard sets.removeValue(forKey: checkout) != nil else { return }
        notes[checkout] = nil
        persist()
    }

    private func persist() {
        if let file { KubeForwardSetStore.save(sets, to: file) }
    }

    /// Save as Set: the forwards running for the binding — the checkout's
    /// own and the page's, never another worktree's — under the set's name.
    @discardableResult
    package func save(running forwards: [KubeForward], checkout: String) -> KubeForwardSet? {
        let mine = forwards.filter { $0.spec.checkout == nil || $0.spec.checkout == checkout }
        let name = set(for: checkout)?.name ?? KubeForwardSet.defaultName(checkout: checkout)
        let made = KubeForwardSet.from(mine, checkout: checkout, name: name)
        guard !made.entries.isEmpty else { return nil }
        save(made)
        return made
    }

    /// Start: the plan, then each start through `KubeForwards` (which asks
    /// `kubectl auth can-i` and resolves the target as any forward does),
    /// marked this checkout's. A forward of this checkout kept stopped from
    /// the last run gives way to the new one. What it said kept in `notes`.
    @discardableResult
    package func start(
        _ checkout: String, forwards: KubeForwards, contexts: KubeContextList, isBound: (Int) -> Bool, tab: UUID? = nil,
        random: () -> Int = { Int.random(in: KubeForwardPortChoice.range) }
    ) -> [KubeForwardSetPlan.Step] {
        guard let set = set(for: checkout) else { return [] }
        let steps = KubeForwardSetPlan.plan(
            set, forwards: forwards.forwards,
            context: { name in
                guard let context = contexts.context(named: name) else { return .missing }
                if context.isProduction { return .production }
                if let refused = KubeProcessCheck.rule(.portForward, for: context).refused { return .refused(refused) }
                return .usable
            }, isBound: isBound, random: random)
        for step in steps {
            guard case .start(let entry, let local, _) = step, let context = contexts.context(named: entry.context) else { continue }
            for old in forwards.forwards where old.state.isStopped && old.spec.checkout == checkout && entry.matches(old.spec) { forwards.stop(old.id) }
            forwards.start(KubeForwardSpec(entry, localPort: local, checkout: checkout, tab: tab), in: context)
        }
        notes[checkout] = steps.compactMap { step in step.note.map { "\(step.entry.said): \($0)" } }
        return steps
    }

    /// Stop: every forward this checkout's set started, by its pid.
    package func stop(_ checkout: String, forwards: KubeForwards) {
        for forward in forwards.forwards where forward.spec.checkout == checkout { forwards.stop(forward.id) }
        notes[checkout] = nil
    }

    /// The forwards this checkout's set started, stopped ones too.
    package func forwards(of checkout: String, in forwards: KubeForwards) -> [KubeForward] {
        forwards.forwards.filter { $0.spec.checkout == checkout }
    }
}
