import Foundation
import XCTest

@testable import Overterm
@testable import OvertermActivity
@testable import OvertermCore

/// The tabs' processes that ended (ACT-N6): the last 15 minutes', newest
/// first, none twice, bounded; peaks the higher of the rows' and the
/// history's. Names are invented.
final class ActivityEndedTests: XCTestCase {
    private func ended(_ pid: pid_t, at seconds: TimeInterval) -> ActivityEndedProcess {
        ActivityEndedProcess(
            process: ActivityTabProcess(
                identity: ActivityProcessID(pid: pid, start: 1), name: "acme-\(pid)", tab: UUID(), tabTitle: "web", started: Date(timeIntervalSince1970: 0)),
            ended: Date(timeIntervalSince1970: seconds))
    }

    func testTheLastFifteenMinutesNewestFirstNoneTwice() {
        let now = Date(timeIntervalSince1970: 2_000)
        let old = ended(1, at: 2_000 - 16 * 60)
        let kept = ended(2, at: 1_500)
        let new = ended(3, at: 1_990)
        let list = ActivityEndedProcess.kept([kept, old], adding: [new, kept], now: now)
        XCTAssertEqual(list.map(\.process.identity.pid), [3, 2], "the old one gone, the kept one once")
        let many = (0..<400).map { ended(pid_t(10 + $0), at: 1_900) }
        XCTAssertEqual(ActivityEndedProcess.kept([], adding: many, now: now).count, ActivityEndedProcess.limit)
    }

    func testItsWords() {
        XCTAssertEqual(ActivityEndedProcess.duration(45), "45 s")
        XCTAssertEqual(ActivityEndedProcess.duration(200), "3 min 20 s")
        XCTAssertEqual(ActivityEndedProcess.duration(120), "2 min")
        XCTAssertEqual(ActivityEndedProcess.duration(7_500), "2 h 5 min")
        var item = ended(4, at: 200)
        item.process.peakCPU = 98
        item.process.peakMemory = 3 << 20
        XCTAssertTrue(item.summary.hasPrefix("ran 3 min 20 s · ended "), item.summary)
        XCTAssertTrue(item.summary.contains("CPU at most 98.0%"), item.summary)
        XCTAssertTrue(item.summary.contains("memory at most"), item.summary)
    }

    func testPeaksRaisedByTheHistory() {
        let process = ActivityTabProcess(
            identity: ActivityProcessID(pid: 5, start: 1), name: "acme", tab: nil, tabTitle: nil, started: Date(), peakCPU: 20, peakMemory: 1 << 20)
        let point = ActivityRing.Point(time: 1, cpu: 75, memory: Float32(4 << 20), energy: .nan, idleWakeups: .nan, diskRead: .nan, diskWritten: .nan)
        let gap = ActivityRing.Point(time: 2, cpu: .nan, memory: .nan, energy: .nan, idleWakeups: .nan, diskRead: .nan, diskWritten: .nan)
        let raised = process.raised(by: [point, gap])
        XCTAssertEqual(raised.peakCPU, 75)
        XCTAssertEqual(raised.peakMemory, 4 << 20)
        XCTAssertEqual(process.raised(by: []).peakCPU, 20)
    }

    /// Kept 15 minutes from when it ended, then gone: 14:59 in, 15:00 out.
    func testExpiredAtFifteenMinutes() {
        let item = ended(6, at: 1_000)
        XCTAssertEqual(ActivityEndedProcess.kept([item], adding: [], now: Date(timeIntervalSince1970: 1_000 + 899)).count, 1)
        XCTAssertTrue(ActivityEndedProcess.kept([item], adding: [], now: Date(timeIntervalSince1970: 1_000 + 900)).isEmpty)
    }

    // MARK: How it ended

    /// A foreground command its shell ran: begun at 100, last seen at 130,
    /// missed by the census at 132.
    private func shellRan(_ pid: pid_t = 9, pane: String = "pane-a") -> ActivityEndedProcess {
        var process = ActivityTabProcess(
            identity: ActivityProcessID(pid: pid, start: 1), name: "acme-build", tab: UUID(), tabTitle: "web", started: Date(timeIntervalSince1970: 100))
        process.pane = pane
        process.shellRan = true
        process.parentName = "zsh"
        process.lastSeen = Date(timeIntervalSince1970: 130)
        return ActivityEndedProcess(process: process, ended: Date(timeIntervalSince1970: 132))
    }

    private func command(_ code: Int, began: TimeInterval = 99.5, finished: TimeInterval = 131) -> ActivityEnding.Finished {
        ActivityEnding.Finished(code: code, began: Date(timeIntervalSince1970: began), finished: Date(timeIntervalSince1970: finished))
    }

    func testItsShellSaysItsCodeOrItsSignal() {
        let item = shellRan()
        let now = Date(timeIntervalSince1970: 133)
        XCTAssertEqual(ActivityEnding.resolve(item, finished: [command(0)], sent: nil, now: now), .exited(0))
        XCTAssertEqual(ActivityEnding.resolve(item, finished: [command(0, began: 10, finished: 20), command(2)], sent: nil, now: now), .exited(2))
        XCTAssertEqual(ActivityEnding.resolve(item, finished: [command(137)], sent: nil, now: now), .signalled(9, code: 137))
        XCTAssertEqual(ActivityEnding.exited(2).words, "exited with code 2")
        XCTAssertEqual(ActivityEnding.exited(0).words, "exited 0")
        XCTAssertEqual(ActivityEnding.signalled(15, code: 143).words, "ended by SIGTERM (its shell said 143)")
        XCTAssertTrue(ActivityEnding.of(code: 130).isKilled)
        XCTAssertEqual(ActivityEnding.of(code: 200), .exited(200), "past the signals: a code")
    }

    func testAnEarlierOrLaterCommandIsNotIts() {
        let item = shellRan()
        // One finished before it was last seen: an earlier command's.
        XCTAssertNil(ActivityEnding.resolve(item, finished: [command(1, finished: 120)], sent: nil, now: Date(timeIntervalSince1970: 133)), "its word may still come")
        // One begun after it started: a later command's.
        let later = ActivityEnding.resolve(item, finished: [command(1, began: 110)], sent: nil, now: Date(timeIntervalSince1970: 150))
        XCTAssertEqual(later, .unknown("its shell said nothing of it (shell integration reports a command's end)"))
    }

    /// The census that catches the shell's next child — its prompt's
    /// `$(…)`, the next thing it runs — just after the command's end was
    /// heard: that child is not given the command's code, nor does it take
    /// the code from the process that ran the command.
    func testOneStartedJustAfterItsCommandFinishedIsNotGivenItsCode() {
        let ran = shellRan(9)
        var next = shellRan(10)
        next.process.name = "zsh"
        next.process.started = Date(timeIntervalSince1970: 131.2)
        next.process.lastSeen = Date(timeIntervalSince1970: 131.8)
        next.ended = Date(timeIntervalSince1970: 132.8)
        let now = Date(timeIntervalSince1970: 150)
        XCTAssertEqual(
            ActivityEnding.resolve(next, finished: [command(3)], others: [ran, next], sent: nil, now: now),
            .unknown("its shell said nothing of it (shell integration reports a command's end)"))
        XCTAssertEqual(ActivityEnding.resolve(ran, finished: [command(3)], others: [ran, next], sent: nil, now: now), .exited(3), "the one that ran it keeps its code")
        // Started before the end was heard but listed only after it: after the command too.
        next.process.started = Date(timeIntervalSince1970: 130.9)
        XCTAssertNotEqual(ActivityEnding.resolve(next, finished: [command(3)], others: [ran, next], sent: nil, now: now), .exited(3))
    }

    /// One its shell ran in its own process group — a hook's, a prompt's —
    /// while the command ran: neither its code nor the command's taken from it.
    func testOneInItsShellsOwnGroupIsNoCommands() {
        let ran = shellRan(9)
        var hook = shellRan(10)
        hook.process.name = "git"
        hook.process.inShellsGroup = true
        hook.process.started = Date(timeIntervalSince1970: 129)
        hook.process.lastSeen = Date(timeIntervalSince1970: 130)
        hook.ended = Date(timeIntervalSince1970: 133)
        let now = Date(timeIntervalSince1970: 150)
        XCTAssertEqual(
            ActivityEnding.resolve(hook, finished: [command(3)], others: [ran, hook], sent: nil, now: now),
            .unknown("its shell ran it in its own process group — for its prompt or a hook, not as a command line — so no command's code is its"))
        XCTAssertEqual(ActivityEnding.resolve(ran, finished: [command(3)], others: [ran, hook], sent: nil, now: now), .exited(3))
    }

    func testAPipelinesCodeIsNobodysInParticular() {
        let item = shellRan(9)
        let other = shellRan(10)
        let said = ActivityEnding.resolve(item, finished: [command(1)], others: [item, other], sent: nil, now: Date(timeIntervalSince1970: 133))
        guard case .unknown(let why)? = said else { return XCTFail("\(String(describing: said))") }
        XCTAssertTrue(why.contains("exited 1"), why)
        XCTAssertTrue(why.contains("2 of its processes"), why)
    }

    func testThePipelinesLastProcessHasItsCode() {
        let item = shellRan(9)
        var earlier = shellRan(10)
        earlier.ended = Date(timeIntervalSince1970: 128)
        earlier.process.lastSeen = Date(timeIntervalSince1970: 127)
        let now = Date(timeIntervalSince1970: 150)
        XCTAssertEqual(ActivityEnding.resolve(item, finished: [command(3)], others: [item, earlier], sent: nil, now: now), .exited(3), "the one that ended last")
        var later = shellRan(11)
        later.process.name = "tee"
        later.ended = Date(timeIntervalSince1970: 134)
        later.process.lastSeen = Date(timeIntervalSince1970: 133)
        XCTAssertEqual(
            ActivityEnding.resolve(item, finished: [command(3, finished: 133.5)], others: [item, later], sent: nil, now: now),
            .unknown("its pane's command exited 3 — that is “tee”'s, which ended after it"))
    }

    func testWhatActivitySentOrWhyNotKnown() {
        var item = shellRan()
        let now = Date(timeIntervalSince1970: 200)
        let sent = ActivityEnding.Sent(what: "SIGTERM", at: Date(timeIntervalSince1970: 131))
        XCTAssertEqual(ActivityEnding.resolve(item, finished: [], sent: sent, now: now), .sent("SIGTERM"))
        XCTAssertEqual(ActivityEnding.sent("SIGTERM").words, "ended after Activity sent SIGTERM")
        XCTAssertEqual(ActivityEnding.resolve(item, finished: nil, sent: nil, now: now), .unknown("its pane closed before its shell said"))
        item.process.shellRan = false
        item.process.childOfShell = true
        XCTAssertEqual(
            ActivityEnding.resolve(item, finished: [command(0)], sent: nil, now: Date(timeIntervalSince1970: 133)),
            .unknown("its shell ran it in the background, and says nothing of a background job's end"), "a background job: never the prompt's code")
        item.process.childOfShell = false
        let notShells = ActivityEnding.resolve(item, finished: [command(0)], sent: nil, now: Date(timeIntervalSince1970: 133))
        XCTAssertEqual(notShells, .unknown("only its parent (“zsh”) learns that, and its parent isn't a pane's shell"), "never another's code")
        XCTAssertTrue(notShells?.words.hasPrefix("how it ended isn't known: ") == true)
        // A signal sent before it started is another's.
        XCTAssertNotEqual(ActivityEnding.resolve(item, finished: nil, sent: ActivityEnding.Sent(what: "SIGTERM", at: Date(timeIntervalSince1970: 50)), now: now), .sent("SIGTERM"))
    }

    // MARK: The filter

    func testTheFilterCountsAndPicksThem() {
        var failed = shellRan(9)
        failed.ending = .exited(2)
        failed.process.peakCPU = 90
        var killed = shellRan(10)
        killed.process.name = "globex-worker"
        killed.ending = .signalled(9, code: 137)
        var fine = shellRan(11)
        fine.ending = .exited(0)
        let list = [failed, killed, fine]
        let now = Date(timeIntervalSince1970: 200)
        func pids(_ text: String) -> [pid_t] { list.filter { ActivityFilter(text).matches($0, now: now) }.map(\.process.identity.pid) }
        XCTAssertEqual(pids("is:ended"), [9, 10, 11])
        XCTAssertEqual(pids("-is:ended"), [], "negated: none of them")
        XCTAssertEqual(pids("status:ended"), [9, 10, 11])
        XCTAssertEqual(pids("exit:>0"), [9, 10])
        XCTAssertEqual(pids("exit:0"), [11])
        XCTAssertEqual(pids("is:killed"), [10])
        XCTAssertEqual(pids("is:failed"), [9, 10])
        XCTAssertEqual(pids("globex"), [10])
        XCTAssertEqual(pids("cpu:>50"), [9], "its peak")
        XCTAssertEqual(pids("pid:11"), [11])
        XCTAssertEqual(pids("port:3000"), [], "what isn't kept of it matches nothing")
        XCTAssertTrue(ActivityFilterKey.help.contains { $0.takes.contains("ended") })
        XCTAssertEqual(ActivityEndedList.count(shown: 2, total: 3), "(2 of 3)")
        XCTAssertEqual(ActivityEndedList.count(shown: 3, total: 3), "(3)")
        XCTAssertEqual(ActivityPageView.counts(ActivitySummary(), ended: 3).hasSuffix(" · 3 ended in 15 min"), true)
    }

    /// A live row: `is:ended` only the one shown once more after it ended.
    func testALiveRowIsNotEnded() {
        var row = ActivityProcessRow(
            id: "r", identity: ActivityProcessID(pid: 4, start: 1), name: "acme", memory: nil, threads: nil, state: .running, started: Date(), startedText: "",
            user: "me", isOwn: true, tab: nil, tabTitle: nil)
        XCTAssertFalse(ActivityFilter("is:ended").matches(row, now: Date()))
        row.ended = true
        XCTAssertTrue(ActivityFilter("is:ended").matches(row, now: Date()))
    }

    // MARK: The strips

    func testTheStripsFromTheRing() {
        var ring = ActivityRing()
        let base: UInt64 = 1_000 * ActivityRing.cellLength
        let identity = ActivityProcessID(pid: 12, start: 1)
        ring.record(.process(identity), ActivityRingSample(cpu: 40, memory: 300 * 1_048_576), at: base)
        ring.record(.process(identity), ActivityRingSample(cpu: 10, memory: 500 * 1_048_576), at: base + 2 * ActivityRing.cellLength)
        let now = base + 2 * ActivityRing.cellLength
        let memory = ring.memoryStrip(.process(identity), now: now)
        XCTAssertEqual(memory?.count, 60)
        XCTAssertEqual(memory?[57] ?? nil, Double(300 * 1_048_576))
        XCTAssertNil(memory?[58] ?? nil, "a gap, never zero")
        XCTAssertEqual(memory?[59] ?? nil, Double(500 * 1_048_576))
        XCTAssertNil(ring.memoryStrip(.process(ActivityProcessID(pid: 1, start: 1))))
        var item = ended(12, at: 0)
        item.process.identity = identity
        let read = ActivityEndedProcess.withStrips([item], ring: ring, now: now)
        XCTAssertEqual(read.first?.cpuStrip?[59] ?? nil, 10)
        XCTAssertEqual(read.first?.memoryStrip, memory)
        XCTAssertEqual(ActivityEndedProcess.withStrips(read, ring: ActivityRing(), now: now).first?.cpuStrip, read.first?.cpuStrip, "what the ring forgot kept as it was")
        // The memory strip's bars: each its share of the peak, a gap a tick.
        let bars = MemoryStripView.bars(memory ?? [], in: CGRect(x: 0, y: 0, width: 60, height: 10))
        XCTAssertEqual(bars[59].rect.height, 10)
        XCTAssertEqual(bars[57].rect.height, 6, accuracy: 0.01)
        XCTAssertFalse(bars[58].sampled)
        XCTAssertEqual(MemoryStripView.summary(memory ?? []).hasPrefix("Memory, the last 15 min in 15 s cells: 500 MB now, peak 500 MB"), true)
        XCTAssertEqual(MemoryStripView.size(1.5 * 1_073_741_824), "1.5 GB")
    }

    // MARK: The page

    /// The page settles each ended one's ending from its pane's commands and
    /// what it sent, never twice; a page not shown wants nothing of the census.
    @MainActor
    func testThePageSettlesHowTheyEndedAndReadsNothingHidden() {
        let monitor = ActivityMonitor(sampler: ActivitySampler(kernel: FakeActivityKernel(uid: 501)))
        let page = ActivityPageModel(monitor: monitor)
        XCTAssertTrue(monitor.demand.isEmpty, "hidden: nothing wanted, so no census and no ended list grows")
        var asked: [String] = []
        page.paneCommands = { tag in
            asked.append(tag)
            return tag == "pane-a" ? [ActivityEnding.Finished(code: 3, began: Date(timeIntervalSince1970: 99), finished: Date(timeIntervalSince1970: 131))] : nil
        }
        let ran = shellRan(9)
        var stopped = shellRan(10, pane: "pane-b")
        stopped.process.shellRan = false
        page.noteSent(stopped.process.identity, "SIGTERM", at: Date(timeIntervalSince1970: 131))
        var settledBefore = shellRan(11)
        settledBefore.process.started = Date(timeIntervalSince1970: 0)
        settledBefore.ending = .exited(0)
        let settled = page.settleEndings([ran, stopped, settledBefore], now: Date(timeIntervalSince1970: 140))
        XCTAssertEqual(settled.map(\.ending), [.exited(3), .sent("SIGTERM"), .exited(0)])
        XCTAssertEqual(asked, ["pane-a", "pane-b"], "each pane's commands read once, and only for one not settled")
        XCTAssertEqual(page.settleEndings(settled, now: Date(timeIntervalSince1970: 140)), settled, "settled: left alone")
        page.selectEnded(nil)
        XCTAssertNil(page.selectedEnded)
        ActivityPageModel.forgetView()
    }
}
