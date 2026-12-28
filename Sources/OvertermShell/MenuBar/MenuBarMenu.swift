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

    /// A figure's bar under its line: how full, and how worried to look.
    package struct Meter: Equatable, Sendable {
        package enum Level: String, Sendable { case normal, warning, critical }

        /// 0…1.
        package var fraction: Double
        package var level: Level

        package init(fraction: Double, level: Level = .normal) {
            self.fraction = min(max(fraction.isFinite ? fraction : 0, 0), 1)
            self.level = level
        }

        /// The level a share is at: warning from `warning`, critical from `critical`.
        package static func level(of fraction: Double, warning: Double, critical: Double) -> Level {
            fraction >= critical ? .critical : fraction >= warning ? .warning : .normal
        }

        /// "62 percent": what VoiceOver says of the bar.
        package var spoken: String { String(format: "%d percent", Int((fraction * 100).rounded())) }
    }

    package struct Row: Equatable, Sendable {
        /// Stable while the menu is open: a row whose id stays is updated
        /// in place.
        package var id: String
        package var title: String
        /// The smaller line under it.
        package var detail: String?
        package var symbol: String?
        /// Nil: a line that only says something — drawn in the label's
        /// colours, never a disabled item's faint grey, and picks nothing.
        package var action: Action?
        /// A bar under the line, for a figure that has a whole.
        package var meter: Meter?
        /// A count beside an action (the Inbox's).
        package var badge: Int?
        /// The smaller line is a warning (memory's pressure, a low volume):
        /// said in its bar's colour.
        package var detailWarns = false

        package init(
            id: String, title: String, detail: String? = nil, symbol: String? = nil, action: Action? = nil, meter: Meter? = nil, badge: Int? = nil,
            detailWarns: Bool = false
        ) {
            self.id = id
            self.title = title
            self.detail = detail
            self.symbol = symbol
            self.action = action
            self.meter = meter
            self.badge = badge
            self.detailWarns = detailWarns
        }

        /// What VoiceOver says of an information line: its words, then its bar's.
        package var spoken: String { ([title, detail, meter?.spoken].compactMap { $0 }).joined(separator: ", ") }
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
        /// Its size, when known: the bar shows how full it is.
        package var total: Int64?

        package init(name: String, free: Int64, isHome: Bool, low: Bool, total: Int64? = nil) {
            self.name = name
            self.free = free
            self.isHome = isHome
            self.low = low
            self.total = total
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
            rows.append(Row(id: "needs.none", title: "Nothing needs you", symbol: "checkmark.circle"))
        }
        for tab in input.waiting.prefix(waitingShown) {
            rows.append(
                Row(id: "tab." + tab.id.uuidString, title: tab.title, detail: detail(of: tab, now: now), symbol: symbol(of: tab.mark), action: .tab(tab.id)))
        }
        let more = input.waiting.count - waitingShown
        if more > 0 {
            rows.append(Row(id: "needs.more", title: String(format: "%d more in the Inbox", more), symbol: "ellipsis.circle", action: .inbox))
        }
        rows.append(
            Row(
                id: "needs.inbox", title: "Open Inbox", symbol: input.waiting.isEmpty ? "tray" : "tray.full", action: .inbox,
                badge: input.waiting.isEmpty ? nil : input.waiting.count))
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
        rows.append(Row(id: "mac.cpu", title: cpu, symbol: "cpu", meter: input.cpu.map(cpuMeter)))
        var memory = "Memory —"
        if let used = input.memoryUsed {
            memory = "Memory " + MenuBarStatus.compact(Int64(clamping: used), binary: true) + " used"
            if let total = input.memoryTotal { memory += " of " + MenuBarStatus.compact(Int64(clamping: total), binary: true) }
        }
        rows.append(
            Row(
                id: "mac.memory", title: memory, detail: input.pressure.map { "Memory pressure: " + $0 }, symbol: "memorychip",
                meter: memoryMeter(used: input.memoryUsed, total: input.memoryTotal, pressure: input.pressure), detailWarns: input.pressure != nil))
        // The home's volume always; another only while it is low.
        for volume in input.volumes where volume.isHome || volume.low {
            rows.append(
                Row(
                    id: "mac.volume." + volume.name, title: volume.name + ": " + MenuBarStatus.compact(volume.free, binary: false) + " available",
                    detail: volume.low ? "Low — the Disk page shows what could go" : nil, symbol: volume.low ? "exclamationmark.triangle" : "internaldrive",
                    meter: diskMeter(volume), detailWarns: volume.low))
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
        rows.append(Row(id: "mac.activity", title: "Open Activity", symbol: "waveform.path.ecg", action: .activity))
        rows.append(Row(id: "mac.disk", title: "Open Disk", symbol: "chart.pie", action: .disk))
        return Section(title: "This Mac", rows: rows)
    }

    /// The CPU's bar: orange from 70%, red from 90%.
    static func cpuMeter(_ cpu: Double) -> Meter {
        let share = min(max(cpu, 0), 1)
        return Meter(fraction: share, level: Meter.level(of: share, warning: 0.7, critical: 0.9))
    }

    /// Memory's bar: how much is used of all of it, coloured by macOS's
    /// pressure — not by the share, which a Mac keeps high on purpose.
    static func memoryMeter(used: UInt64?, total: UInt64?, pressure: String?) -> Meter? {
        guard let used, let total, total > 0 else { return nil }
        let level: Meter.Level = pressure == "critical" ? .critical : pressure == "warning" ? .warning : .normal
        return Meter(fraction: Double(used) / Double(total), level: level)
    }

    /// A volume's bar: how full it is; red while under `disk.lowSpaceGB`.
    static func diskMeter(_ volume: Volume) -> Meter? {
        guard let total = volume.total, total > 0 else { return nil }
        let full = 1 - Double(min(max(volume.free, 0), total)) / Double(total)
        return Meter(fraction: full, level: volume.low ? .critical : .normal)
    }

    /// A quota's bar: orange from 75%, red from 90%.
    static func usageMeter(_ percent: Double) -> Meter {
        let share = min(max(percent / 100, 0), 1)
        return Meter(fraction: share, level: Meter.level(of: share, warning: 0.75, critical: 0.9))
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
            rows.append(
                Row(
                    id: "agents.spend", title: String(format: "Today ≈ $%.2f", total), detail: "An estimate at list API prices — not your bill",
                    symbol: "dollarsign.circle"))
        }
        rows.append(Row(id: "agents.usage", title: "Open Usage", symbol: "chart.bar", action: .usage))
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
        return Row(id: id, title: title, detail: detail.isEmpty ? nil : detail, symbol: "gauge.with.needle", meter: usageMeter(used))
    }

    static func clipboard(_ input: Input) -> Section {
        if input.clipboardOn {
            return Section(
                title: "Clipboard History",
                rows: [
                    Row(id: "clip.state", title: "On", symbol: "doc.on.clipboard"),
                    Row(id: "clip.open", title: "Open Clipboard History", symbol: "list.clipboard", action: .clipboardHistory),
                ])
        }
        return Section(
            title: "Clipboard History",
            rows: [
                Row(id: "clip.state", title: "Off", symbol: "doc.on.clipboard"),
                Row(id: "clip.turnOn", title: "Turn On…", symbol: "switch.2", action: .clipboardSettings),
            ])
    }

    static let footer = Section(
        title: nil,
        rows: [
            Row(id: "footer.window", title: "New Window", symbol: "macwindow.badge.plus", action: .newWindow),
            Row(id: "footer.settings", title: "Settings…", symbol: "gearshape", action: .settings),
        ])

    /// Every row's id, in order: whether an open menu can be updated in place.
    package var shape: [String] { sections.flatMap { [$0.title ?? ""] + $0.rows.map(\.id) } }
}
