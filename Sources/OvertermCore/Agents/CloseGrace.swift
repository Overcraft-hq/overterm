import Foundation

/// How long a closed tab goes on running before it is ended
/// (docs/design/keepalive/design.md, 4). Counted on the uptime clock: the
/// Mac asleep, nothing runs and no second of it passes.
package struct GraceClock: Equatable, Sendable {
    package let deadline: TimeInterval

    package init(seconds: Int, now: TimeInterval = GraceClock.now) { deadline = now + TimeInterval(seconds) }

    /// Seconds the Mac has been awake since it started.
    package static var now: TimeInterval { ProcessInfo.processInfo.systemUptime }

    package func left(_ now: TimeInterval = GraceClock.now) -> TimeInterval { max(deadline - now, 0) }
    package func isOver(_ now: TimeInterval = GraceClock.now) -> Bool { now >= deadline }

    /// "0:24", never "0:00" while it still runs.
    package func words(_ now: TimeInterval = GraceClock.now) -> String {
        let seconds = Int(left(now).rounded(.up))
        return String(format: "%d:%02d", seconds / 60, seconds % 60)
    }
}

/// The words of a close that leaves its programs a moment.
package enum CloseGrace {
    /// The most closed tabs kept running: a sixth ends the oldest.
    package static let limit = 5

    /// After "Still running: … ." in the close sheet. `busy`: how many of
    /// the tabs run something; `key`: Reopen Closed Tab's, as bound now.
    package static func sheet(busy: Int, seconds: Int, key: String?) -> String {
        let time = seconds == 1 ? "1 second" : "\(seconds) seconds"
        let back = key ?? "Reopen Closed Tab"
        if busy == 1 { return "It keeps running for \(time): \(back) brings it back. Then it is ended." }
        if busy <= limit { return "They keep running for \(time): \(back) brings them back. Then they are ended." }
        return "The last \(limit) keep running for \(time): \(back) brings them back. Then they are ended; the others end now."
    }

    /// What a window's close and quitting say of the tabs still in their
    /// grace: they end with it.
    package static func ending(_ titles: [String]) -> String {
        guard let first = titles.first else { return "" }
        if titles.count == 1 { return "“\(first)”, closed a moment ago, still runs and ends too." }
        let named = titles.prefix(3).map { "“\($0)”" }.joined(separator: ", ")
        let more = titles.count > 3 ? " and \(titles.count - 3) more" : ""
        return "\(named)\(more), closed a moment ago, still run and end too."
    }
}
