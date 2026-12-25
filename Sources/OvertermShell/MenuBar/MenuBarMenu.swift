import Foundation

/// The menu behind the menu bar item, as sections of rows, from what the
/// app's models already hold when it opens — the census's latest snapshot,
/// the disk guard's last read, the usage models' figures. Pure: the item
/// (`MenuBarItem`) turns it into an `NSMenu`.
package struct MenuBarMenu: Equatable, Sendable {
    /// What a row does when picked.
    package enum Action: Equatable, Sendable {
        case tab(UUID)
        case inbox
        case activity
        case disk
        case usage
        case clipboardHistory
        /// Settings ▸ Clipboard, where the history is turned on: a held
        /// security setting is never changed from here.
        case clipboardSettings
        case newWindow
        case settings
    }

    package struct Row: Equatable, Sendable {
        /// Stable while the menu is open: a row whose id stays is updated
        /// in place.
        package var id: String
        package var title: String
        /// The smaller line under it.
        package var detail: String?
        package var symbol: String?
        /// Nil: a line that only says something.
        package var action: Action?

        package init(id: String, title: String, detail: String? = nil, symbol: String? = nil, action: Action? = nil) {
            self.id = id
            self.title = title
            self.detail = detail
            self.symbol = symbol
            self.action = action
        }
    }

    package struct Section: Equatable, Sendable {
        /// Its header; nil for the footer.
        package var title: String?
        package var rows: [Row]

        package init(title: String?, rows: [Row]) {
            self.title = title
            self.rows = rows
        }
    }

    package var sections: [Section]

    /// A tab that needs you, as the Inbox would list it.
    package struct WaitingTab: Equatable, Sendable {
        package var id: UUID
        package var title: String
        package var mark: Mark
        /// "Claude", when the tab has an agent.
        package var agent: String?
        /// "Window 2", only when more than one window is open.
        package var window: String?
        /// What it said, when it said something specific.
        package var note: String?
        package var waitingSince: Date?

        package enum Mark: String, Sendable { case waiting, failed, done }

        package init(
            id: UUID, title: String, mark: Mark, agent: String? = nil, window: String? = nil, note: String? = nil, waitingSince: Date? = nil
        ) {
            self.id = id
            self.title = title
            self.mark = mark
            self.agent = agent
            self.window = window
            self.note = note
            self.waitingSince = waitingSince
        }
    }

    /// A volume's free space, as `DiskSpaceGuard` last read it.
    package struct Volume: Equatable, Sendable {
        package var name: String
        package var free: Int64
        package var isHome: Bool
        /// Under `disk.lowSpaceGB`.
        package var low: Bool

        package init(name: String, free: Int64, isHome: Bool, low: Bool) {
            self.name = name
            self.free = free
            self.isHome = isHome
            self.low = low
        }
    }

    /// Everything the menu says, gathered when it opens.
    package struct Input: Equatable, Sendable {
        /// The longest waiting first (`AttentionWatch.waiting`).
        package var waiting: [WaitingTab] = []
        /// "2 waiting · 1 failed": the strip's chip's and the Inbox's words.
        package var summary: String = ""
        package var cpu: Double?
        package var memoryUsed: UInt64?
        package var memoryTotal: UInt64?
        /// "warning", "critical"; nil while normal or unknown.
        package var pressure: String?
        package var volumes: [Volume] = []
        package var working = 0
        package var waitingAgents = 0
        package var usage: [MenuBarUsage] = []
        package var clipboardOn = false
        /// Only from models already loaded: nil says nothing.
        package var listening: Int?
        package var containers: Int?
        package var forwards: Int?

        package init() {}
    }

    /// Tabs listed before "N more in the Inbox".
    package static let waitingShown = 8

    package static func make(_ input: Input, now: Date = Date()) -> MenuBarMenu {
        MenuBarMenu(sections: [needsYou(input, now: now), thisMac(input), agents(input, now: now), clipboard(input), footer])
    }

    // MARK: Sections

    static func needsYou(_ input: Input, now: Date) -> Section {
        var rows: [Row] = []
        if input.waiting.isEmpty {
            rows.append(Row(id: "needs.none", title: "Nothing needs you"))
        }
        for tab in input.waiting.prefix(waitingShown) {
            rows.append(
                Row(id: "tab." + tab.id.uuidString, title: tab.title, detail: detail(of: tab, now: now), symbol: symbol(of: tab.mark), action: .tab(tab.id)))
        }
        let more = input.waiting.count - waitingShown
        if more > 0 {
            rows.append(Row(id: "needs.more", title: String(format: "%d more in the Inbox", more), action: .inbox))
        }
        rows.append(Row(id: "needs.inbox", title: "Open Inbox", symbol: "tray", action: .inbox))
        let title = input.waiting.isEmpty ? "Needs You" : "Needs You — " + input.summary
        return Section(title: title, rows: rows)
    }

    /// "Claude · Window 2 · waiting 4 min": what the row is, where, and how
    /// long — or its note.
    static func detail(of tab: WaitingTab, now: Date) -> String? {
        var parts: [String] = []
        if let agent = tab.agent { parts.append(agent) }
        if let window = tab.window { parts.append(window) }
        switch tab.mark {
        case .waiting:
            if let since = tab.waitingSince { parts.append(TabActivity.waited(since: since, now: now)) } else { parts.append("waiting") }
        case .failed: parts.append("failed")
        case .done: parts.append("finished")
        }
        if let note = tab.note, !note.isEmpty { parts.append(note) }
        return parts.joined(separator: " · ")
    }

    static func symbol(of mark: WaitingTab.Mark) -> String {
        switch mark {
        case .waiting: "exclamationmark.circle"
        case .failed: "xmark.circle"
        case .done: "checkmark.circle"
        }
    }

    static func thisMac(_ input: Input) -> Section {
        var rows: [Row] = []
        let cpu = input.cpu.map { String(format: "CPU %d%%", Int((min(max($0, 0), 1) * 100).rounded())) } ?? "CPU —"
        rows.append(Row(id: "mac.cpu", title: cpu, symbol: "cpu"))
        var memory = "Memory —"
        if let used = input.memoryUsed {
            memory = "Memory " + MenuBarStatus.compact(Int64(clamping: used), binary: true) + " used"
            if let total = input.memoryTotal { memory += " of " + MenuBarStatus.compact(Int64(clamping: total), binary: true) }
        }
        rows.append(Row(id: "mac.memory", title: memory, detail: input.pressure.map { "Memory pressure: " + $0 }, symbol: "memorychip"))
        // The home's volume always; another only while it is low.
        for volume in input.volumes where volume.isHome || volume.low {
            rows.append(
                Row(
                    id: "mac.volume." + volume.name, title: volume.name + ": " + MenuBarStatus.compact(volume.free, binary: false) + " available",
                    detail: volume.low ? "Low — the Disk page shows what could go" : nil, symbol: volume.low ? "exclamationmark.triangle" : "internaldrive"
                ))
        }
        if input.volumes.isEmpty { rows.append(Row(id: "mac.volume", title: "Disk —", symbol: "internaldrive")) }
        if let listening = input.listening, listening > 0 {
            rows.append(Row(id: "mac.listening", title: listening == 1 ? "1 port listening in your tabs" : String(format: "%d ports listening in your tabs", listening), symbol: "network"))
        }
        if let containers = input.containers, containers > 0 {
            rows.append(Row(id: "mac.containers", title: containers == 1 ? "1 container running" : String(format: "%d containers running", containers), symbol: "shippingbox"))
        }
        if let forwards = input.forwards, forwards > 0 {
            rows.append(Row(id: "mac.forwards", title: forwards == 1 ? "1 Kubernetes forward" : String(format: "%d Kubernetes forwards", forwards), symbol: "arrow.left.arrow.right"))
        }
        rows.append(Row(id: "mac.activity", title: "Open Activity", action: .activity))
        rows.append(Row(id: "mac.disk", title: "Open Disk", action: .disk))
        return Section(title: "This Mac", rows: rows)
    }

    static func agents(_ input: Input, now: Date) -> Section {
        var rows: [Row] = []
        let working = input.working == 1 ? "1 working" : String(format: "%d working", input.working)
        let waiting = input.waitingAgents == 1 ? "1 waiting" : String(format: "%d waiting", input.waitingAgents)
        rows.append(Row(id: "agents.counts", title: working + " · " + waiting, symbol: "hammer"))
        for usage in input.usage {
            rows.append(usageRow(usage, now: now))
        }
        let spent = input.usage.compactMap(\.spentToday).filter { $0 > 0 }
        if !spent.isEmpty {
            let total = spent.reduce(0, +)
            rows.append(Row(id: "agents.spend", title: String(format: "Today ≈ $%.2f", total), detail: "An estimate at list API prices — not your bill"))
        }
        rows.append(Row(id: "agents.usage", title: "Open Usage", action: .usage))
        return Section(title: "Agents", rows: rows)
    }

    /// "Claude — 5-hour 62% used", "as of 12 min ago · resets in 2 h"; a
    /// window that has started again since says so, with no percentage.
    static func usageRow(_ usage: MenuBarUsage, now: Date) -> Row {
        let id = "usage." + usage.provider
        let age = usage.asOf.map { "as of " + MenuBarStatus.age(since: $0, now: now) }
        guard let used = usage.usedPercent, let meter = usage.meter else {
            let detail = ["every window has started again since its figures", age].compactMap { $0 }.joined(separator: " · ")
            return Row(id: id, title: usage.provider + " — rolled over", detail: detail, symbol: "gauge.with.needle")
        }
        let title = String(format: "%@ — %@ %d%% used", usage.provider, meter, Int(used.rounded()))
        let detail = [age, usage.resets.isEmpty ? nil : usage.resets].compactMap { $0 }.joined(separator: " · ")
        return Row(id: id, title: title, detail: detail.isEmpty ? nil : detail, symbol: "gauge.with.needle")
    }

    static func clipboard(_ input: Input) -> Section {
        if input.clipboardOn {
            return Section(
                title: "Clipboard History",
                rows: [
                    Row(id: "clip.state", title: "On", symbol: "doc.on.clipboard"),
                    Row(id: "clip.open", title: "Open Clipboard History", action: .clipboardHistory),
                ])
        }
        return Section(
            title: "Clipboard History",
            rows: [
                Row(id: "clip.state", title: "Off", symbol: "doc.on.clipboard"),
                Row(id: "clip.turnOn", title: "Turn On…", action: .clipboardSettings),
            ])
    }

    static let footer = Section(
        title: nil,
        rows: [
            Row(id: "footer.window", title: "New Window", action: .newWindow),
            Row(id: "footer.settings", title: "Settings…", action: .settings),
        ])

    /// Every row's id, in order: whether an open menu can be updated in place.
    package var shape: [String] { sections.flatMap { [$0.title ?? ""] + $0.rows.map(\.id) } }
}
