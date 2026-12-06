import AppKit
import Combine

/// When the Mac slept lately, the app's: a scheduled prompt that went late
/// says whether it was because the Mac was asleep at its time
/// (`PromptQueue.Late`). Only times, kept in memory, the last few.
@MainActor
package final class MacSleepLog {
    package static let shared = MacSleepLog()

    /// The sleeps that ended, oldest first.
    package private(set) var intervals: [DateInterval] = []
    private var sleptAt: Date?
    private var cancellables: Set<AnyCancellable> = []
    private static let kept = 8

    /// Listens once, for every window.
    package func start() {
        guard cancellables.isEmpty else { return }
        let center = NSWorkspace.shared.notificationCenter
        center.publisher(for: NSWorkspace.willSleepNotification)
            .receive(on: DispatchQueue.main)
            .sink { [weak self] _ in self?.sleptAt = Date() }
            .store(in: &cancellables)
        center.publisher(for: NSWorkspace.didWakeNotification)
            .receive(on: DispatchQueue.main)
            .sink { [weak self] _ in self?.woke(at: Date()) }
            .store(in: &cancellables)
    }

    package func woke(at now: Date) {
        guard let sleptAt, sleptAt < now else { return }
        intervals.append(DateInterval(start: sleptAt, end: now))
        if intervals.count > Self.kept { intervals.removeFirst(intervals.count - Self.kept) }
        self.sleptAt = nil
    }
}
