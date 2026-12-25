import Foundation

/// An agent driving the page (browser UX, stage 3; `BrowserDriving`): each
/// call of its tab's agents is a `BrowserDrivingCall`, begun and ended in
/// `BrowserMCP.callTool` on every page it drives — the page it is about,
/// and one it opens or selects (`BrowserWorkspace.agentCalls`) — so the band
/// shows while one runs and for a moment after; the person's Take Over holds
/// the next ones, Stop ends those in flight, the whole call.
extension BrowserSession {
    /// An agent's call began on this page.
    package func agentCallBegan(asker: String, call: BrowserDrivingCall? = nil) {
        drivingCalls += 1
        if let call { openCalls.append(call) }
        drivingLinger?.cancel()
        drivingLinger = nil
        driving = BrowserDriving.State(asker: asker, lastAction: driving?.lastAction, running: true)
    }

    /// An agent's call on this page ended, having done `action`; the band
    /// stays `BrowserDriving.linger` seconds after the last one.
    package func agentCallEnded(action: String?, call: BrowserDrivingCall? = nil) {
        drivingCalls = max(0, drivingCalls - 1)
        if let call { openCalls.removeAll { $0 === call } }
        if let action, !action.isEmpty { driving?.lastAction = action }
        guard drivingCalls == 0 else { return }
        driving?.running = false
        drivingLinger?.cancel()
        drivingLinger = Task { @MainActor [weak self] in
            try? await Task.sleep(nanoseconds: UInt64(BrowserDriving.linger * 1_000_000_000))
            guard let self, !Task.isCancelled, self.drivingCalls == 0 else { return }
            self.driving = nil
        }
    }

    /// Stop: the agent's calls in flight end now — the whole call, not only
    /// what it waits on in the page — saying the person stopped them.
    package func stopAgent() {
        for call in openCalls { call.stop(.stoppedByPerson) }
        endCalls(BrowserError.stoppedByPerson)
        drivingLinger?.cancel()
        drivingLinger = nil
        driving = nil
    }

    /// Take Over: the calls in flight end, and the next ones are held until Give Back.
    package func takeOver() {
        guard !isTakenOver else { return }
        isTakenOver = true
        for call in openCalls { call.stop(.takenOver) }
        endCalls(BrowserError.takenOver)
        driving?.running = false
    }

    /// Give Back: the agent's calls run again.
    package func giveBack() {
        guard isTakenOver else { return }
        isTakenOver = false
        if drivingCalls == 0 { driving = nil }
    }
}

/// What a call's answer is carried out of its task in.
package final class BrowserCallAnswer: @unchecked Sendable {
    package let value: [String: Any]
    init(_ value: [String: Any]) { self.value = value }
}

/// One agent call on the browser (browser UX): the pages it drives — the
/// band on each while it runs —, its work as a task the person's Stop or
/// Take Over cancels whole (a `browser_wait` between polls, a script, a
/// load), and why it was stopped.
@MainActor
package final class BrowserDrivingCall {
    package let asker: String
    package private(set) var pages: [BrowserSession] = []
    /// Why the person ended it; nil while it may run.
    package private(set) var stopped: BrowserError?
    private var task: Task<BrowserCallAnswer, Error>?

    package init(asker: String) { self.asker = asker }

    /// `page` driven by this call from now on: its band, its Stop.
    package func drive(_ page: BrowserSession) {
        guard !pages.contains(where: { $0 === page }) else { return }
        pages.append(page)
        page.agentCallBegan(asker: asker, call: self)
    }

    /// The call's work, as a task Stop and Take Over cancel; their error
    /// rather than the cancellation is what it throws.
    package func run(_ body: @escaping @MainActor () async throws -> [String: Any]) async throws -> [String: Any] {
        if let stopped { throw stopped }
        let task = Task { @MainActor in BrowserCallAnswer(try await body()) }
        self.task = task
        defer { self.task = nil }
        do {
            let answer = try await task.value
            if let stopped { throw stopped }
            return answer.value
        } catch {
            if let stopped { throw stopped }
            throw error
        }
    }

    /// The person ended it: its task cancelled.
    package func stop(_ reason: BrowserError) {
        guard stopped == nil else { return }
        stopped = reason
        task?.cancel()
    }

    /// The call ended: every page it drove told, the band lingering.
    package func end(action: String?) {
        for page in pages { page.agentCallEnded(action: action, call: self) }
        pages = []
    }
}
