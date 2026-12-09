#if E2E
import AppKit
import Combine

/// Activity's history on the page (docs/design/activity/analysis.md, 6.7,
/// 6.11, 10.3; stage 4): a strip on the run's own rows, the meters' and the
/// detail's charts — `Charts/`' time charts under `activity.chart.` —, a
/// new process tinted and an ended one shown once more. The run's own
/// processes only; pids and counts are all it says.
extension E2ERunner {
    package func activityHistoryChecks(tab: Tab) async {
        let page = app.activityPage
        func ownRows() -> [ActivityProcessRow] { page.content.processes.filter { $0.tab == tab.id && !$0.ended } }
        // The strips are the list's: made for the rows it draws (10.4).
        func listed() -> [ActivityProcessRow] {
            page.content.list.compactMap { item in
                guard case .process(let row) = item, row.tab == tab.id, !row.ended else { return nil }
                return row
            }
        }
        let stripped = await eventually(10) { listed().contains { ($0.strip?.last ?? nil) != nil } }
        check(
            "the run's own rows carry a strip of 60 cells, the newest read", stripped && listed().allSatisfy { $0.strip == nil || $0.strip?.count == 60 },
            "\(listed().filter { $0.strip != nil }.count) of \(listed().count) rows")
        check("CPU, 15 min is a column by default", page.columns(.processes).contains { $0.id == "cpu15" })
        let drawn = await eventually(5) {
            self.app.pages.view(.activity).flatMap { Self.accessibilityElement("activity.strip", in: $0) } != nil
        }
        check("and its strips are drawn", drawn)

        // The meters' 15 minutes: the Mac's CPU and memory as time charts.
        let meters = await eventually(10) {
            let shown = TimeChartRegistry.shared.identifiers()
            return shown.contains("activity.chart.system.cpu") && shown.contains("activity.chart.system.memory")
        }
        check("the meters draw the Mac's CPU and memory over time", meters, "\(TimeChartRegistry.shared.identifiers().count) charts")

        // The detail's charts: the server's CPU and memory, plotted.
        if let server = ownRows().first(where: { !$0.listening.isEmpty }) {
            page.selection = [server.id]
            let id = "activity.chart.process.\(server.identity.pid).cpu"
            let charted = await eventually(10) {
                TimeChartRegistry.shared.chart(id)?.plot != nil && TimeChartRegistry.shared.chart("activity.chart.process.\(server.identity.pid).memory") != nil
            }
            check("the detail charts its CPU and memory", charted, "pid \(server.identity.pid)")
            let points = TimeChartRegistry.shared.chart(id)?.data.series.first?.points.count ?? 0
            check("from what was read since", points > 0, "\(points) points")
            page.selection = []
        } else {
            check("a server row to select", false)
        }

        // New and ended (6.7): a sleep started now is tinted; once it has
        // ended its row shows once more, "ended". The order held takes no
        // new rows: the pointer leaves the list first, and new is "absent
        // from the rows shown", whatever its age at the tick.
        if let view = app.pages.view(.activity), let table = WorkspacePages.firstTable(in: view) as? ResourceTableView { table.interaction?(.exit) }
        let free = await eventually(10) { !page.orderHeld && page.waiting == nil }
        check("the order isn't held: new rows come with the next tick", free, "held \(page.orderHeld)")
        // The ticks asked for here, not left to the loop's timer: a window
        // not in front may nap, and its timer with it — a check of what a
        // tick shows never waits on one.
        // A tick a second, looked at every 50 ms: an ended row lasts a build.
        func ticking(_ seconds: Double, _ condition: () -> Bool) async -> Bool {
            let deadline = Date().addingTimeInterval(seconds)
            var next = Date()
            while !condition() {
                guard Date() < deadline else { return false }
                if Date() >= next {
                    next = Date().addingTimeInterval(1)
                    _ = await ActivityMonitor.shared.tick()
                }
                await pause(0.05)
            }
            return true
        }
        // The rows of a tick now: a sleep an earlier part started (the held
        // order's) is told apart from this one.
        let builds = page.builds
        _ = await ActivityMonitor.shared.tick()
        _ = await eventually(5) { page.builds > builds }
        let earlier = Set(ownRows().filter { $0.name == "sleep" }.map(\.identity))
        func started() -> ActivityProcessRow? { ownRows().first { $0.name == "sleep" && !earlier.contains($0.identity) } }
        let pane = tab.terminal
        // 8 s: a full tick on a busy Mac (CI's) takes seconds, and a 4 s
        // sleep started and ended between two of them, never listed.
        pane.insertText("sleep 8 &")
        pane.pressReturn()
        // Every rows published are watched, not only those standing at a
        // look: what the sleep's row said the first time it was listed, and
        // what was shown before it, are the check's words when it fails.
        final class First {
            var identity: ActivityProcessID?
            var words = "never listed"
            var tinted = false
            var shown: Date?
        }
        let first = First()
        first.shown = page.content.madeAt
        let firstWatch = page.$content.sink { content in
            let row = content.processes.first { $0.tab == tab.id && !$0.ended && $0.name == "sleep" && !earlier.contains($0.identity) }
            if let row {
                if first.identity == nil {
                    first.identity = row.identity
                    let after = first.shown.map { row.started.timeIntervalSince($0) }
                    first.words = "first listed \(row.isNew ? "new" : "not new"), started \(after.map { String(format: "%+.3f s", $0) } ?? "?") from the rows shown before it"
                }
                if row.isNew { first.tinted = true }
            } else if first.identity == nil {
                first.shown = content.madeAt
            }
        }
        let fresh = await ticking(15) { first.tinted }
        check("a process started a moment ago is tinted new", fresh, "\(earlier.count) earlier sleeps; \(first.words)")
        firstWatch.cancel()
        let newPID = first.identity ?? started()?.identity
        // An ended row lasts one build, and two builds may land within one
        // look (the loop's tick and one asked here): every rows published
        // are watched, not only those standing at each look.
        final class Seen { var ended = false }
        let seen = Seen()
        let watch = page.$content.sink { content in
            if content.processes.contains(where: { $0.identity == newPID && $0.ended }) { seen.ended = true }
        }
        let ended = await ticking(20) { seen.ended }
        watch.cancel()
        let last = page.content.processes.first { $0.identity == newPID }
        check(
            "ended, it is shown once more, dimmed", ended,
            "pid \(newPID?.pid ?? -1); \(last.map { $0.ended ? "ended" : "listed, not ended" } ?? "not listed"), tick \(page.latest?.tick ?? -1) of \(ActivityMonitor.shared.snapshot?.tick ?? -1), builds \(page.builds), paused \(page.paused), wanting \(page.wanting), held \(page.orderHeld), sampling \(ActivityMonitor.shared.isSampling), \(page.content.processes.count) rows"
        )
        let gone = await ticking(10) { !page.content.processes.contains { $0.identity == newPID } }
        check("then goes", gone)
        await activityEndedChecks(tab: tab, background: newPID)
    }

    /// "Ended in the last 15 min" (ACT-N6): the sleep above kept, counted,
    /// its background job's end not known; a foreground command's exit code
    /// as its shell said it; `is:ended` and `exit:` pick them; a press
    /// shows its detail with its CPU and memory charts.
    private func activityEndedChecks(tab: Tab, background: ActivityProcessID?) async {
        let page = app.activityPage
        // A tick a second asked here, looked at every 50 ms, as above.
        func ticking(_ seconds: Double, _ condition: () -> Bool) async -> Bool {
            let deadline = Date().addingTimeInterval(seconds)
            var next = Date()
            while !condition() {
                guard Date() < deadline else { return false }
                if Date() >= next {
                    next = Date().addingTimeInterval(1)
                    _ = await ActivityMonitor.shared.tick()
                }
                await pause(0.05)
            }
            return true
        }
        func item(_ identity: ActivityProcessID?) -> ActivityEndedProcess? { page.ended.first { $0.process.identity == identity } }
        let kept = await ticking(10) { item(background)?.ending != nil }
        check(
            "an ended process is kept in the Ended group, counted in the header", kept && ActivityPageView.counts(page.content.summary, ended: page.ended.count).contains(" ended in 15 min"),
            item(background).map { "\($0.summary)" } ?? "pid \(background?.pid ?? -1) not kept; \(page.ended.count) ended")
        if case .unknown? = item(background)?.ending {
            check("a background job's end isn't known, and it says why", true)
        } else {
            check("a background job's end isn't known, and it says why", false, item(background)?.ending?.words ?? "none")
        }
        check("its strips from the ring", item(background)?.cpuStrip?.count == 60 && item(background)?.memoryStrip?.count == 60)

        // A foreground command its shell ran: its own code, as the shell said.
        let pane = tab.terminal
        let script = out("ended-exit.sh")
        try? "sleep 4\nexit 3\n".write(to: script, atomically: true, encoding: .utf8)
        final class Seen { var identity: ActivityProcessID? }
        let seen = Seen()
        let watch = page.$content.sink { content in
            if seen.identity == nil, let row = content.processes.first(where: { $0.tab == tab.id && !$0.ended && $0.command?.contains("ended-exit.sh") == true }) {
                seen.identity = row.identity
            }
        }
        pane.insertText("/bin/sh \(script.path)")
        pane.pressReturn()
        let listed = await ticking(15) { seen.identity != nil }
        watch.cancel()
        let exited = await ticking(20) { item(seen.identity)?.ending != nil }
        check(
            "a foreground command that exited 3: \"exited with code 3\", its shell's word", listed && exited && item(seen.identity)?.ending == .exited(3),
            (listed ? (item(seen.identity)?.ending?.words ?? "not settled; \(item(seen.identity) == nil ? "not kept" : "kept")") : "never listed")
                + "; its pane's: "
                + page.ended.filter { $0.process.pane == item(seen.identity)?.process.pane && $0.process.shellRan }.map {
                    "\($0.process.name) \($0.process.identity.pid) \($0.process.started.timeIntervalSince1970)–\($0.ended.timeIntervalSince1970)"
                }.joined(separator: ", "))

        // The filter's words: `is:ended` keeps the group, `exit:3` that one, `-is:ended` none.
        page.setFilter("is:ended", for: .processes)
        let both = page.endedShown.map(\.process.identity)
        page.setFilter("exit:3", for: .processes)
        let three = page.endedShown.map(\.process.identity)
        let threeWords = page.endedShown.map { "\($0.process.name) \($0.process.identity.pid)" }.joined(separator: ", ")
        page.setFilter("-is:ended", for: .processes)
        let none = page.endedShown.isEmpty
        page.setFilter("", for: .processes)
        check(
            "the filter: is:ended lists them, exit:3 the one, -is:ended none",
            both.contains { $0 == background } && both.contains { $0 == seen.identity } && three == [seen.identity].compactMap { $0 } && none,
            "\(both.count), \(three.count) (\(threeWords)), \(none)")

        // Drawn under the list, and a press shows its detail with its charts.
        // The scenario keeps the accessibility tree on for its whole run.
        let drawn = await eventually(5) { self.app.pages.view(.activity).flatMap { Self.accessibilityElement("activity.ended.header", in: $0) } != nil }
        check("the group is drawn under Processes' list", drawn)
        if let identity = seen.identity {
            page.selectEnded(identity.id)
            let charted = await eventually(10) {
                TimeChartRegistry.shared.chart("activity.chart.ended.\(identity.pid).cpu") != nil
                    && TimeChartRegistry.shared.chart("activity.chart.ended.\(identity.pid).memory") != nil
            }
            check("selected, its detail charts its CPU and memory", charted && page.endedDetail?.item.id == identity.id, "pid \(identity.pid)")
            page.selection = []
            if let first = page.content.processes.first(where: { !$0.ended }) { page.selection = [first.id] }
            check("a live row selected puts it away", page.selectedEnded == nil)
            page.selection = []
        }
        page.endedFolded = true
        check("folded, and kept so", AppEnvironment.defaults.bool(forKey: ActivityPageModel.endedFoldedKey))
        page.endedFolded = false
    }
}
#endif
