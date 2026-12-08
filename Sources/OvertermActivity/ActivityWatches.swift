import Combine
import Foundation

/// "Tell me when" (ACT-N2): a process's end, a port starting to listen,
/// or a port let go — said on a tab's mark, the Inbox and a notification
/// once it comes true, whether or not the page shows.
package struct ActivityWatch: Equatable, Identifiable, Sendable {
    package enum Kind: Equatable, Sendable {
        /// Notify When It Ends: that process, by identity, gone.
        case ends(ActivityProcessID, name: String)
        /// Tell Me When :N Listens — and, `open`, its address opened.
        case listens(port: Int, proto: String, open: Bool)
        /// Tell Me When :N Is Free.
        case frees(port: Int, proto: String)
    }

    package var id = UUID()
    package var kind: Kind
    /// The tab it is said on: the process's, else the one selected when
    /// it was asked; nil, the key window's selected one.
    package var tab: UUID?
    package var since: Date

    package init(id: UUID = UUID(), kind: Kind, tab: UUID?, since: Date = Date()) {
        self.id = id
        self.kind = kind
        self.tab = tab
        self.since = since
    }

    /// What it waits for: "“acme-server” (pid 4242) to end", ":3000 to listen".
    package var said: String {
        switch kind {
        case .ends(let identity, let name): "“\(ActivityText.title(name))” (pid \(identity.pid)) to end"
        case .listens(let port, let proto, let open): ":\(port)\(proto == "tcp" ? "" : "/\(proto)") to listen" + (open ? ", then open it" : "")
        case .frees(let port, let proto): ":\(port)\(proto == "tcp" ? "" : "/\(proto)") to be free"
        }
    }

    /// The address a listening watch opens, when asked to; nil otherwise.
    package var opens: URL? {
        guard case .listens(let port, "tcp", true) = kind else { return nil }
        return URL(string: "http://localhost:\(port)")
    }

    /// What `snapshot` says of it: the words its mark and notification
    /// say once it came true; nil while it hasn't. Pure.
    package func outcome(in snapshot: ActivitySnapshot) -> String? {
        switch kind {
        case .ends(let identity, let name):
            guard snapshot.table.process(identity) == nil else { return nil }
            return "“\(ActivityText.title(name))” (pid \(identity.pid)) ended"
        case .listens(let port, let proto, _):
            guard let holder = ListeningPorts.holders(of: port, proto: proto, in: snapshot).first else { return nil }
            let name = snapshot.name(of: holder).map { "“\(ActivityText.title($0))” (pid \(holder.pid))" } ?? "pid \(holder.pid)"
            return ":\(port) is listening — \(name)"
        case .frees(let port, let proto):
            guard ListeningPorts.holders(of: port, proto: proto, in: snapshot).isEmpty else { return nil }
            return ":\(port) is free"
        }
    }
}

/// The watches asked for (ACT-N2), the app's. While there is one, it is
/// checked every `poll` against a one-off census — the latest full
/// snapshot when one is that young, as the page's own reads are while it
/// shows — so a watch costs at most one census every 5 s for the app,
/// however many there are, and nothing once none is left. At most
/// `limit`, each given up after `lifetime`; memory only.
@MainActor
package final class ActivityWatches: ObservableObject {
    package static let shared = ActivityWatches()

    package static let limit = 10
    package static let lifetime: TimeInterval = 4 * 3_600
    package static let poll: Duration = .seconds(5)

    @Published package private(set) var watches: [ActivityWatch] = []
    /// A watch that came true, with its words: the window holding its tab
    /// marks it.
    package let fired = PassthroughSubject<(ActivityWatch, String), Never>()
    /// The census it is checked against: one no older than the poll.
    package var census: @MainActor () async -> ActivitySnapshot? = {
        await ActivityMonitor.shared.census(within: 5_000_000_000)
    }
    /// Whether it may poll at all: Activity on.
    package var enabled: @MainActor () -> Bool = { Settings.shared.activityEnabled }
    private var loop: Task<Void, Never>?
    private var generation = 0

    package init() {}

    /// `kind` watched, said on `tab`. Why not, when it isn't: too many, or
    /// the same one already.
    @discardableResult
    package func add(_ kind: ActivityWatch.Kind, tab: UUID?) -> String? {
        guard enabled() else { return "Activity is off: nothing is watched." }
        guard !watches.contains(where: { $0.kind == kind }) else { return "Already watched." }
        guard watches.count < Self.limit else { return "\(Self.limit) watches already: stop one first." }
        watches.append(ActivityWatch(kind: kind, tab: tab))
        start()
        return nil
    }

    package func cancel(_ id: UUID) {
        watches.removeAll { $0.id == id }
        if watches.isEmpty { stop() }
    }

    /// Every watch checked against `snapshot`: those come true fired and
    /// dropped, with those past their lifetime.
    package func check(_ snapshot: ActivitySnapshot, now: Date = Date()) {
        var left: [ActivityWatch] = []
        var came: [(ActivityWatch, String)] = []
        for watch in watches {
            if let said = watch.outcome(in: snapshot) {
                came.append((watch, said))
            } else if now.timeIntervalSince(watch.since) < Self.lifetime {
                left.append(watch)
            }
        }
        if left != watches { watches = left }
        for (watch, said) in came { fired.send((watch, said)) }
        if watches.isEmpty { stop() }
    }

    private func start() {
        guard loop == nil else { return }
        generation += 1
        let mine = generation
        loop = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: Self.poll)
                guard let self, !Task.isCancelled else { return }
                guard self.enabled(), !self.watches.isEmpty else {
                    if !self.watches.isEmpty { self.watches = [] }
                    self.ended(mine)
                    return
                }
                if let snapshot = await self.census() { self.check(snapshot) }
            }
        }
    }

    /// The loop `mine` ended on its own: another may start.
    private func ended(_ mine: Int) {
        if generation == mine { loop = nil }
    }

    private func stop() {
        loop?.cancel()
        loop = nil
    }
}
