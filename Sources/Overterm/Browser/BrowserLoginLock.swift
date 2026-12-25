import AppKit
import LocalAuthentication

/// When saved passwords are unlocked (R3): the first fill or reveal asks
/// for Touch ID or the account's password; then they stay unlocked until
/// the screen locks, the Mac sleeps, or nobody has used them — nor the Mac
/// — for `browser.passwordsLockAfter` minutes. Pure.
package struct BrowserLoginLockState: Equatable, Sendable {
    package private(set) var unlockedAt: Date?
    package private(set) var lastUse: Date?

    package init() {}

    /// Unlocked at `now`: not past `idle` since the last use, nor the Mac
    /// idle that long (`systemIdle`, seconds since the last input).
    package func isUnlocked(now: Date, idle: TimeInterval, systemIdle: TimeInterval = 0) -> Bool {
        guard let unlockedAt else { return false }
        let last = max(lastUse ?? unlockedAt, unlockedAt)
        return now.timeIntervalSince(last) < idle && systemIdle < idle
    }

    package mutating func unlock(at now: Date) {
        unlockedAt = now
        lastUse = now
    }

    package mutating func use(at now: Date) { if unlockedAt != nil { lastUse = now } }

    package mutating func lock() {
        unlockedAt = nil
        lastUse = nil
    }
}

/// The app's one lock over saved passwords.
@MainActor
package final class BrowserLoginLock: ObservableObject {
    package static let shared = BrowserLoginLock()

    @Published package private(set) var state = BrowserLoginLockState()
    /// Asks the person: Touch ID or the account's password. An isolated
    /// run never asks: it refuses unless a scenario sets its own answer.
    package var authenticate: @MainActor (String) async -> Bool = BrowserLoginLock.defaultAuthenticate

    private static func defaultAuthenticate(_ reason: String) async -> Bool {
        guard !AppEnvironment.isIsolated else { return false }
        return await systemAuthenticate(reason)
    }
    /// The clock, and the Mac's idle seconds — a test's own.
    package var now: () -> Date = Date.init
    package var systemIdle: () -> TimeInterval = { BrowserLoginLock.secondsSinceInput() }
    private var watchers: [NSObjectProtocol] = []
    private var timer: Timer?

    package var idle: TimeInterval { TimeInterval(Settings.shared.browserPasswordsLockAfter) * 60 }

    package var isUnlocked: Bool { state.isUnlocked(now: now(), idle: idle, systemIdle: systemIdle()) }

    /// Unlocked, asking first when it isn't; false when the person didn't.
    package func unlock(reason: String) async -> Bool {
        if isUnlocked {
            state.use(at: now())
            return true
        }
        state.lock()
        guard await authenticate(reason) else { return false }
        state.unlock(at: now())
        watch()
        return true
    }

    /// A fill or a reveal while unlocked: the idle clock starts again.
    package func used() { if isUnlocked { state.use(at: now()) } }

    package func lock() {
        state.lock()
        timer?.invalidate()
        timer = nil
    }

    /// The screen locking, the Mac or its screens sleeping, the session
    /// switched away: locked. A minute's check for the idle limit.
    private func watch() {
        if watchers.isEmpty { watchers = Self.observeLocking { [weak self] in self?.lock() } }
        guard timer == nil else { return }
        timer = Self.minuteTimer { [weak self] in
            guard let self else { return }
            if !self.isUnlocked { self.lock() }
        }
    }

    /// Built outside the main actor: the notifications' blocks are called
    /// on the main queue, and hop onto the main actor there.
    nonisolated private static func observeLocking(_ lock: @escaping @MainActor () -> Void) -> [NSObjectProtocol] {
        let block: @Sendable (Notification) -> Void = { _ in MainActor.assumeIsolated { lock() } }
        let distributed = DistributedNotificationCenter.default()
        let workspace = NSWorkspace.shared.notificationCenter
        return [
            distributed.addObserver(forName: Notification.Name("com.apple.screenIsLocked"), object: nil, queue: .main, using: block),
            workspace.addObserver(forName: NSWorkspace.willSleepNotification, object: nil, queue: .main, using: block),
            workspace.addObserver(forName: NSWorkspace.screensDidSleepNotification, object: nil, queue: .main, using: block),
            workspace.addObserver(forName: NSWorkspace.sessionDidResignActiveNotification, object: nil, queue: .main, using: block),
        ]
    }

    nonisolated private static func minuteTimer(_ tick: @escaping @MainActor () -> Void) -> Timer {
        Timer.scheduledTimer(withTimeInterval: 60, repeats: true) { _ in MainActor.assumeIsolated { tick() } }
    }

    nonisolated private static func secondsSinceInput() -> TimeInterval {
        guard let any = CGEventType(rawValue: ~0) else { return 0 }
        return CGEventSource.secondsSinceLastEventType(.combinedSessionState, eventType: any)
    }

    /// LocalAuthentication's own sheet: Touch ID, else the account's
    /// password. The async variant, so nothing main-actor is handed to its queue.
    nonisolated package static func systemAuthenticate(_ reason: String) async -> Bool {
        let context = LAContext()
        var error: NSError?
        guard context.canEvaluatePolicy(.deviceOwnerAuthentication, error: &error) else { return false }
        return (try? await context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason)) ?? false
    }
}
