import Foundation

/// An agent driving the page (browser UX, stage 3; `BrowserDriving`): each
/// call of its tab's agents begins and ends here (`BrowserMCP.callTool`),
/// so the band shows while one runs and for a moment after; the person's
/// Take Over holds the next ones, Stop ends those in flight.
extension BrowserSession {
    /// An agent's call began on this page.
    package func agentCallBegan(asker: String) {
        drivingCalls += 1
        drivingLinger?.cancel()
        drivingLinger = nil
        driving = BrowserDriving.State(asker: asker, lastAction: driving?.lastAction, running: true)
    }

    /// An agent's call on this page ended, having done `action`; the band
    /// stays `BrowserDriving.linger` seconds after the last one.
    package func agentCallEnded(action: String?) {
        drivingCalls = max(0, drivingCalls - 1)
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

    /// Stop: the agent's calls in flight end now, saying the person stopped them.
    package func stopAgent() {
        endCalls(BrowserError.stoppedByPerson)
        drivingLinger?.cancel()
        drivingLinger = nil
        driving = nil
    }

    /// Take Over: the calls in flight end, and the next ones are held until Give Back.
    package func takeOver() {
        guard !isTakenOver else { return }
        isTakenOver = true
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
