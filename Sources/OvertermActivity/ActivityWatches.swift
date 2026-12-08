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
        /// Tell Me When :N Is Free: only a port seen held by a process of
        /// the user's — the only ones a census sees holding one.
        case frees(port: Int, proto: String)
    }

    package var id = UUID()
    package var kind: Kind
    /// A free watch's port was seen held by a process of the user's when
    /// it was asked: only then does nothing holding it mean it was let go.
    /// Another user's, root's or launchd's holder is never seen by the
    /// census, so its port would look free from the start.
    package var seenHeld = false
    /// The tab it is said on: the process's, else the one selected when
    /// it was asked; nil, the key window's selected one.
    package var tab: UUID?
    package var since: Date

    package init(id: UUID = UUID(), kind: Kind, tab: UUID?, since: Date = Date(), seenHeld: Bool = false) {
        self.id = id
        self.kind = kind
        self.seenHeld = seenHeld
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
            guard seenHeld, ListeningPorts.holders(of: port, proto: proto, in: snapshot).isEmpty else { return nil }
            return ":\(port) is free"
        }
    }

    /// Whether a Listening row's port can be watched until it is free: one
    /// a process of the user's holds — not another user's, root's, a
    /// launchd socket's or a container's published port nobody here is
    /// seen holding; the census would find those free at once. Pure.
    package static func watchesFree(_ row: ActivityPortRow) -> Bool {
        guard row.kind == .listener, row.user == nil, row.holder != nil else { return false }
        switch row.portOwner {
        case .system, .launchdSocket, .macOS: return false
        default: return true
        }
    }

    /// Why a port nobody of the user's holds isn't watched until free.
    package static func notHeld(port: Int, proto: String) -> String {
        "Nothing of yours listens on :\(port)\(proto == "tcp" ? "" : "/\(proto)") now. Activity sees only your own processes' ports, so it can't tell when another's is let go."
    }
}

/// The watches asked for (ACT-N2), the app's. While there is one, it is
/// checked against a one-off census — the latest full snapshot when one
/// is young enough, as the page's own reads are while it shows — every
/// `poll` while an Activity page shows, every `hiddenPoll` while none
/// does (the census has no lighter one-off: a full read is the cost) —
/// so the watches cost at most one census every 15 s for the app while
/// Activity is hidden, however many there are, and nothing once none is
/// left. At most
/// `limit`, each given up after `lifetime`; memory only.
@MainActor
package final class ActivityWatches: ObservableObject {
    package static let shared = ActivityWatches()

    package static let limit = 10
    package static let lifetime: TimeInterval = 4 * 3_600
    package static let poll: Duration = .seconds(5)
    package static let hiddenPoll: Duration = .seconds(15)

    /// How long to wait between checks. Pure.
    package static func interval(pageShown: Bool) -> Duration { pageShown ? poll : hiddenPoll }

    @Published package private(set) var watches: [ActivityWatch] = []
    /// A watch that came true, with its words: the window holding its tab
    /// marks it.
    package let fired = PassthroughSubject<(ActivityWatch, String), Never>()
    /// The census it is checked against: one no older than the hidden
    /// poll — while a page shows, the monitor's own reads are younger.
    package var census: @MainActor () async -> ActivitySnapshot? = {
        await ActivityMonitor.shared.census(within: 15_000_000_000)
    }
    /// Whether an Activity page shows in a window now (the windows say).
    package var pageShown: @MainActor () -> Bool = { false }
    /// Whether it may poll at all: Activity on.
    package var enabled: @MainActor () -> Bool = { Settings.shared.activityEnabled }
    private var loop: Task<Void, Never>?
    private var generation = 0

    package init() {}

    /// `kind` watched, said on `tab`. Why not, when it isn't: too many,
    /// the same one already, or a port to be free that wasn't seen held
    /// by a process of the user's (`seenHeld`).
    @discardableResult
    package func add(_ kind: ActivityWatch.Kind, tab: UUID?, seenHeld: Bool = false) -> String? {
        guard enabled() else { return "Activity is off: nothing is watched." }
        if case .frees(let port, let proto) = kind, !seenHeld { return ActivityWatch.notHeld(port: port, proto: proto) }
        guard !watches.contains(where: { $0.kind == kind }) else { return "Already watched." }
        guard watches.count < Self.limit else { return "\(Self.limit) watches already: stop one first." }
        watches.append(ActivityWatch(kind: kind, tab: tab, seenHeld: seenHeld))
        start()
        return nil
    }

    /// A port typed to be watched until free: whether a process of the
    /// user's holds it is read now, from a census no older than the poll.
    package func addFree(port: Int, proto: String, tab: UUID?) async -> String? {
        guard enabled() else { return "Activity is off: nothing is watched." }
        let held = await census().map { !ListeningPorts.holders(of: port, proto: proto, in: $0).isEmpty } ?? false
        return add(.frees(port: port, proto: proto), tab: tab, seenHeld: held)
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
                guard let wait = self.map({ Self.interval(pageShown: $0.pageShown()) }) else { return }
                try? await Task.sleep(for: wait)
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
