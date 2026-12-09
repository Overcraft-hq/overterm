import Foundation

/// A process of a tab as the next rows remember it (ACT-N6): its name, its
/// tab, when it started, and the most CPU and memory read of it while the
/// page showed — carried from one build to the next, so one that ends is
/// listed with them whatever the filter shows.
package struct ActivityTabProcess: Equatable, Sendable {
    package var identity: ActivityProcessID
    package var name: String
    package var tab: UUID?
    package var tabTitle: String?
    package var started: Date
    package var peakCPU: Double?
    package var peakMemory: UInt64?
    /// Its pane's tag, while a pane placed it.
    package var pane: String?
    /// The pane's shell ran it in the foreground: its shell hears how it
    /// ended and says so (`COMMAND_FINISHED`) — the only parent Overterm
    /// hears from.
    package var shellRan = false
    /// Its parent is its pane's shell, in the foreground or not.
    package var childOfShell = false
    /// In its shell's own process group: the shell ran it without job
    /// control — a prompt's `$(…)`, a hook's — where a command line's job
    /// gets a group of its own. No command's code is its.
    package var inShellsGroup = false
    /// Its parent's name: the one that learns how it ended.
    package var parentName: String?
    /// The last census that listed it: it ended after this.
    package var lastSeen: Date?

    package init(
        identity: ActivityProcessID, name: String, tab: UUID?, tabTitle: String?, started: Date, peakCPU: Double? = nil, peakMemory: UInt64? = nil
    ) {
        self.identity = identity
        self.name = name
        self.tab = tab
        self.tabTitle = tabTitle
        self.started = started
        self.peakCPU = peakCPU
        self.peakMemory = peakMemory
    }

    /// `row` as remembered, over what was remembered of it before: its
    /// peaks the higher of the two. Pure.
    /// `shellRan`, `parentName`: what its census said of its parent;
    /// `seen`, that census's date.
    package static func remembered(
        _ row: ActivityProcessRow, before: ActivityTabProcess?, shellRan: Bool = false, childOfShell: Bool = false, inShellsGroup: Bool = false,
        parentName: String? = nil, seen: Date? = nil
    ) -> ActivityTabProcess {
        var kept = before ?? ActivityTabProcess(identity: row.identity, name: row.name, tab: row.tab, tabTitle: row.tabTitle, started: row.started)
        kept.name = row.name
        if case .pane(let tag)? = row.owner?.place { kept.pane = tag }
        kept.shellRan = shellRan
        kept.childOfShell = childOfShell || shellRan
        kept.inShellsGroup = inShellsGroup
        kept.parentName = parentName ?? kept.parentName
        kept.lastSeen = seen ?? kept.lastSeen
        kept.tab = row.tab ?? kept.tab
        kept.tabTitle = row.tabTitle ?? kept.tabTitle
        if let cpu = row.cpu { kept.peakCPU = max(kept.peakCPU ?? 0, cpu) }
        if let memory = row.memory { kept.peakMemory = max(kept.peakMemory ?? 0, memory) }
        return kept
    }

    /// The peaks raised by what the history kept of it (`ActivityRing`'s
    /// cells: each one's highest CPU, its footprint). Pure.
    package func raised(by points: [ActivityRing.Point]) -> ActivityTabProcess {
        var raised = self
        for point in points where !point.isBreak {
            raised.peakCPU = max(raised.peakCPU ?? 0, Double(point.cpu))
            if !point.memory.isNaN, point.memory > 0 { raised.peakMemory = max(raised.peakMemory ?? 0, UInt64(point.memory)) }
        }
        return raised
    }
}

/// A process of a tab that ended in the last 15 minutes (ACT-N6): kept in
/// memory only, never written; listed by the page's Ended button.
package struct ActivityEndedProcess: Equatable, Identifiable, Sendable {
    package var process: ActivityTabProcess
    /// The census it was first missing from: it ended before this.
    package var ended: Date
    /// How it ended, where that can be known (`ActivityEnding.resolve`);
    /// nil while its shell's word may still come.
    package var ending: ActivityEnding?
    /// Its CPU and footprint, a cell of 15 s each, from Activity's ring
    /// (`ActivityRing.cpuStrip`, `memoryStrip`): refreshed with each build
    /// while the ring keeps them, never read again from the Mac.
    package var cpuStrip: [Double?]?
    package var memoryStrip: [Double?]?

    package init(process: ActivityTabProcess, ended: Date, ending: ActivityEnding? = nil) {
        self.process = process
        self.ended = ended
        self.ending = ending
    }

    package var id: String { process.identity.id }

    /// How long it lived, at most.
    package var lifetime: TimeInterval { max(ended.timeIntervalSince(process.started), 0) }

    /// How long it is kept: the history's window.
    package static let window: TimeInterval = 15 * 60
    /// The most kept.
    package static let limit = 300

    /// `kept` with `adding` before it, newest first, none older than the
    /// window at `now`, none twice, at most `limit`. Pure.
    package static func kept(_ kept: [ActivityEndedProcess], adding: [ActivityEndedProcess], now: Date) -> [ActivityEndedProcess] {
        var seen: Set<String> = []
        var list: [ActivityEndedProcess] = []
        for item in adding.sorted(by: { $0.ended > $1.ended }) + kept where now.timeIntervalSince(item.ended) < window {
            guard seen.insert(item.id).inserted else { continue }
            list.append(item)
            if list.count == limit { break }
        }
        return list
    }

    /// `list` with its strips read again from `ring` at `now`: what the
    /// ring forgot, kept as it was. Pure.
    package static func withStrips(_ list: [ActivityEndedProcess], ring: ActivityRing, now: UInt64) -> [ActivityEndedProcess] {
        list.map { item in
            var item = item
            let key = ActivityRingKey.process(item.process.identity)
            if let cpu = ring.cpuStrip(key, now: now) { item.cpuStrip = cpu }
            if let memory = ring.memoryStrip(key, now: now) { item.memoryStrip = memory }
            return item
        }
    }

    /// "3 min 20 s", "45 s", "2 h 5 min". Pure.
    package static func duration(_ seconds: TimeInterval) -> String {
        let total = Int(max(seconds, 0).rounded())
        if total < 60 { return "\(total) s" }
        if total < 3_600 { return total % 60 == 0 ? "\(total / 60) min" : "\(total / 60) min \(total % 60) s" }
        let minutes = (total % 3_600) / 60
        return minutes == 0 ? "\(total / 3_600) h" : "\(total / 3_600) h \(minutes) min"
    }

    /// Its line under its name: "ran 3 min 20 s · ended 14:02 · exited
    /// with code 2 · CPU at most 98.0% · memory at most 1.2 GB".
    package var summary: String {
        var words = ["ran \(Self.duration(lifetime))", "ended \(ActivityRows.clock(ended))", ending?.words ?? ActivityEnding.waiting]
        if let cpu = process.peakCPU { words.append("CPU at most \(ActivityRows.percent(cpu))%") }
        if let memory = process.peakMemory { words.append("memory at most \(ActivityRows.bytes(memory))") }
        return words.joined(separator: " · ")
    }
}

/// How a process that ended ended (ACT-N6), where it can be known. Only
/// its parent collects that (`wait`): Overterm hears it only of what a
/// pane's shell ran in the foreground — the shell says the command's exit
/// code (`COMMAND_FINISHED`, `CommandLedger`), 128 + N for signal N —, and
/// of what Activity itself sent a signal to. Anything else is said not to
/// be known, and why. Pure.
package enum ActivityEnding: Equatable, Sendable {
    /// It exited with this code, as its shell said.
    case exited(Int)
    /// A signal ended it, as its shell said: 128 + the signal's number.
    case signalled(Int32, code: Int)
    /// It ended after Activity sent it this (`SIGTERM`, ⌃C, Quit); its own
    /// code isn't heard.
    case sent(String)
    /// Not known, and why.
    case unknown(String)

    /// What a row says while its shell's word may still come.
    package static let waiting = "how it ended: reading"
    /// How long a shell's word is waited for after the census that missed it.
    package static let wait: TimeInterval = 10

    /// "exited 0", "exited with code 2", "ended by SIGTERM (its shell said
    /// 143)", "ended after Activity sent SIGTERM", "how it ended isn't
    /// known: …".
    package var words: String {
        switch self {
        case .exited(0): "exited 0"
        case .exited(let code): "exited with code \(code)"
        case .signalled(let signal, let code): "ended by \(Self.name(signal)) (its shell said \(code))"
        case .sent(let what): "ended after Activity sent \(what)"
        case .unknown(let why): "how it ended isn't known: \(why)"
        }
    }

    /// The code its shell said; nil when none was heard.
    package var code: Int? {
        switch self {
        case .exited(let code), .signalled(_, let code): code
        case .sent, .unknown: nil
        }
    }

    /// A signal ended it, as far as is known: `is:killed`.
    package var isKilled: Bool {
        switch self {
        case .signalled, .sent: true
        case .exited, .unknown: false
        }
    }

    /// It ended badly, as far as is known: a code other than 0, or a
    /// signal — `is:failed`.
    package var isFailure: Bool {
        switch self {
        case .exited(let code): code != 0
        case .signalled, .sent: true
        case .unknown: false
        }
    }

    /// A shell's code read: above 128 by a signal's number, that signal.
    package static func of(code: Int) -> ActivityEnding {
        if code > 128, code - 128 <= 31 { return .signalled(Int32(code - 128), code: code) }
        return .exited(code)
    }

    /// "SIGTERM", "SIGKILL", else "signal 40".
    package static func name(_ signal: Int32) -> String {
        let names = [
            1: "SIGHUP", 2: "SIGINT", 3: "SIGQUIT", 4: "SIGILL", 5: "SIGTRAP", 6: "SIGABRT", 7: "SIGEMT", 8: "SIGFPE", 9: "SIGKILL", 10: "SIGBUS",
            11: "SIGSEGV", 12: "SIGSYS", 13: "SIGPIPE", 14: "SIGALRM", 15: "SIGTERM", 16: "SIGURG", 17: "SIGSTOP", 18: "SIGTSTP", 19: "SIGCONT",
            20: "SIGCHLD", 21: "SIGTTIN", 22: "SIGTTOU", 23: "SIGIO", 24: "SIGXCPU", 25: "SIGXFSZ", 26: "SIGVTALRM", 27: "SIGPROF",
            28: "SIGWINCH", 29: "SIGINFO", 30: "SIGUSR1", 31: "SIGUSR2",
        ]
        return names[Int(signal)] ?? "signal \(signal)"
    }

    /// A command its pane finished: its code, and when it began and
    /// finished (`CommandBlock.finishedAt` less its seconds).
    package struct Finished: Equatable, Sendable {
        package var code: Int
        package var began: Date
        package var finished: Date

        package init(code: Int, began: Date, finished: Date) {
            self.code = code
            self.began = began
            self.finished = finished
        }
    }

    /// What Activity sent a process, and when (`ActivityPageModel.noteSent`).
    package struct Sent: Equatable, Sendable {
        package var what: String
        package var at: Date

        package init(what: String, at: Date) {
            self.what = what
            self.at = at
        }
    }

    /// How `item` ended. `finished`: its pane's finished commands, nil when
    /// the pane is gone; `others`: the other processes of its pane its
    /// shell ran that ended too — a pipeline's, whose one code is its last
    /// command's; `sent`: what Activity sent it. Nil while its shell's word
    /// may still come (`wait`).
    /// Two ends this close were seen missing by the same census.
    static let together: TimeInterval = 0.5

    package static func resolve(
        _ item: ActivityEndedProcess, finished: [Finished]?, others: [ActivityEndedProcess] = [], sent: Sent?, now: Date
    ) -> ActivityEnding? {
        let process = item.process
        if process.shellRan, !process.inShellsGroup, let finished {
            // Its command: begun by the time it started (`began` is when its
            // end was heard less its seconds, so heard late it is late too),
            // and its end heard after the census that last listed it — that
            // census is stamped before it reads, and the shell says a command
            // ended only once it has reaped it — and soon after the one that
            // missed it. No slack past the end: a process the shell started
            // after the command, its prompt's, was listed only after it.
            func ran(_ command: Finished, _ process: ActivityTabProcess, ended: Date) -> Bool {
                !process.inShellsGroup && command.began <= process.started.addingTimeInterval(2) && process.started <= command.finished
                    && (process.lastSeen ?? process.started) <= command.finished && command.finished <= ended.addingTimeInterval(wait)
            }
            if let command = finished.last(where: { ran($0, process, ended: item.ended) }) {
                // The shell's status is its pipeline's last process's: one of
                // the command's that ended later has it, and several missed
                // by the same census can't be told apart.
                let peers = others.filter { other in
                    other.id != item.id && other.process.pane == process.pane && other.process.shellRan && ran(command, other.process, ended: other.ended)
                }
                if let later = peers.filter({ $0.ended.timeIntervalSince(item.ended) > together }).max(by: { $0.ended < $1.ended }) {
                    return .unknown("its pane's command exited \(command.code) — that is “\(later.process.name)”'s, which ended after it")
                }
                let alongside = peers.count { abs($0.ended.timeIntervalSince(item.ended)) <= together }
                if alongside > 0 {
                    return .unknown(
                        "its pane's command exited \(command.code), but \(alongside + 1) of its processes ended with it — whose code that is isn't known")
                }
                return of(code: command.code)
            }
            if now.timeIntervalSince(item.ended) < wait { return nil }
        }
        if let sent, sent.at >= process.started, sent.at <= item.ended { return .sent(sent.what) }
        if process.shellRan, process.inShellsGroup {
            return .unknown("its shell ran it in its own process group — for its prompt or a hook, not as a command line — so no command's code is its")
        }
        if process.shellRan {
            return .unknown(finished == nil ? "its pane closed before its shell said" : "its shell said nothing of it (shell integration reports a command's end)")
        }
        if process.childOfShell { return .unknown("its shell ran it in the background, and says nothing of a background job's end") }
        let parent = process.parentName.map { " (“\($0)”)" } ?? ""
        return .unknown("only its parent\(parent) learns that, and its parent isn't a pane's shell")
    }
}

/// An ended process's detail (ACT-N6): its row, and its CPU and memory
/// over what the ring still keeps of it — `ActivityHistoryCharts`' charts,
/// `activity.chart.ended.<pid>.cpu` and `.memory`. Pure; made off the main
/// thread.
package struct ActivityEndedDetail: Equatable, Sendable {
    package var item: ActivityEndedProcess
    package var charts: [TimeChartData] = []

    package static func make(_ item: ActivityEndedProcess, in snapshot: ActivitySnapshot) -> ActivityEndedDetail {
        ActivityEndedDetail(
            item: item,
            charts: ActivityHistoryCharts.charts(
                .process(item.process.identity), subject: "ended.\(item.process.identity.pid)", measures: Array(ActivityHistoryCharts.processMeasures.prefix(2)),
                in: snapshot))
    }

    package static func read(_ item: ActivityEndedProcess, in snapshot: ActivitySnapshot) async -> ActivityEndedDetail {
        await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async { continuation.resume(returning: make(item, in: snapshot)) }
        }
    }
}
