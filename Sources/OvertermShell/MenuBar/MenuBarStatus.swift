import Foundation

/// Settings ▸ General ▸ Menu Bar, read once: when the item is in the menu
/// bar and what its button says beside its icon. Pure.
package struct MenuBarOptions: Equatable, Sendable {
    /// `general.menuBarItem`.
    package enum Presence: String, CaseIterable, Sendable {
        /// Only while a tab in any window needs you: the item as it always was.
        case whileNeeded
        case always
        case never
    }

    package var presence: Presence = .whileNeeded
    /// `general.menuBarCPU`, `…Memory`, `…Disk`, `…Usage`, `…Working`: off
    /// by default, so the button says nothing new unless asked to.
    package var cpu = false
    package var memory = false
    package var disk = false
    package var usage = false
    package var working = false

    package init(
        presence: Presence = .whileNeeded, cpu: Bool = false, memory: Bool = false, disk: Bool = false, usage: Bool = false,
        working: Bool = false
    ) {
        self.presence = presence
        self.cpu = cpu
        self.memory = memory
        self.disk = disk
        self.usage = usage
        self.working = working
    }

    /// The census's meters are wanted while the button shows one of them.
    package var readsMeters: Bool { cpu || memory }

    /// Whether the button says anything but the needs-you count.
    package var showsNumbers: Bool { cpu || memory || disk || usage || working }

    /// The keys, as `SettingsSchema` declares them.
    package static let keyPrefix = "general.menuBar"
    package static let presenceKey = "general.menuBarItem"
    package static let cpuKey = "general.menuBarCPU"
    package static let memoryKey = "general.menuBarMemory"
    package static let diskKey = "general.menuBarDisk"
    package static let usageKey = "general.menuBarUsage"
    package static let workingKey = "general.menuBarWorking"

    /// What the settings say, from a lookup of the file's values.
    package static func from(string: (String) -> String, bool: (String) -> Bool) -> MenuBarOptions {
        MenuBarOptions(
            presence: Presence(rawValue: string(presenceKey)) ?? .whileNeeded, cpu: bool(cpuKey), memory: bool(memoryKey),
            disk: bool(diskKey), usage: bool(usageKey), working: bool(workingKey))
    }
}

/// One quota line: a provider's tightest window as the strip's gauge reads
/// it, with how old its figures are (CLAUDE.md: show the age, never a
/// stale percentage as current). Pure.
package struct MenuBarUsage: Equatable, Sendable {
    /// "Claude", "Codex".
    package var provider: String
    /// "5-hour", "Weekly"; nil when every window has rolled over since.
    package var meter: String?
    /// 0…100; nil when the window it was read in has started again.
    package var usedPercent: Double?
    /// When the provider's own figures were taken; nil when they are ours,
    /// read just now.
    package var asOf: Date?
    /// "resets in 2 h 14 m", "" when unknown.
    package var resets: String = ""
    /// Today's estimate at list prices, where the logs were priced.
    package var spentToday: Double?

    package init(
        provider: String, meter: String?, usedPercent: Double?, asOf: Date? = nil, resets: String = "", spentToday: Double? = nil
    ) {
        self.provider = provider
        self.meter = meter
        self.usedPercent = usedPercent
        self.asOf = asOf
        self.resets = resets
        self.spentToday = spentToday
    }

    /// Figures older than this say their age in the button too.
    package static let oldAfter: TimeInterval = 3600
}

/// What the button may say, gathered by the item from models already
/// loaded — never read for it. Pure.
package struct MenuBarFacts: Equatable, Sendable {
    package var needsYou = 0
    /// "2 waiting · 1 failed" (`AttentionSummary`): what the tooltip says
    /// of them, in the strip's chip's and the Inbox's words.
    package var summary: String?
    /// The whole CPU's busy share, 0…1; nil until two reads measured it.
    package var cpu: Double?
    package var memoryUsed: UInt64?
    package var diskFree: Int64?
    /// The strip's gauge's figure; nil when no agent wrote a limit down.
    package var gauge: MenuBarUsage?
    package var working = 0

    package init(
        needsYou: Int = 0, summary: String? = nil, cpu: Double? = nil, memoryUsed: UInt64? = nil, diskFree: Int64? = nil,
        gauge: MenuBarUsage? = nil, working: Int = 0
    ) {
        self.needsYou = needsYou
        self.summary = summary
        self.cpu = cpu
        self.memoryUsed = memoryUsed
        self.diskFree = diskFree
        self.gauge = gauge
        self.working = working
    }
}

/// The button: its icon, its segments, and what they say aloud. Pure.
package enum MenuBarStatus {
    /// One figure in the button.
    package struct Segment: Equatable, Sendable {
        package enum Kind: String, Sendable {
            case needsYou, cpu, memory, disk, usage, working
        }

        package var kind: Kind
        /// The figure alone, beside its symbol: "23%", "14G".
        package var text: String
        /// What it says in the tooltip: "CPU 23%".
        package var label: String
        /// What it says aloud: "CPU 23 percent".
        package var spoken: String

        /// The SF Symbol drawn before it; nil for the needs-you count,
        /// which follows the item's own icon.
        package var symbol: String? {
            switch kind {
            case .needsYou: nil
            case .cpu: "cpu"
            case .memory: "memorychip"
            case .disk: "internaldrive"
            case .usage: "gauge.with.needle"
            case .working: "hammer"
            }
        }
    }

    /// Whether the item is in the menu bar.
    package static func isShown(_ options: MenuBarOptions, needsYou: Int) -> Bool {
        switch options.presence {
        case .never: false
        case .always: true
        case .whileNeeded: needsYou > 0
        }
    }

    /// The item's own icon: the Inbox's tray, full while anything needs you.
    package static func icon(needsYou: Int) -> String { needsYou > 0 ? "tray.full" : "tray" }

    /// The button's figures, in a fixed order: the needs-you count (only
    /// when above zero), then each the options ask for. A figure not
    /// measured yet is a dash, never a zero.
    package static func segments(_ facts: MenuBarFacts, options: MenuBarOptions, now: Date = Date()) -> [Segment] {
        var segments: [Segment] = []
        if facts.needsYou > 0 {
            let count = String(format: "%d", facts.needsYou)
            let tabs = facts.needsYou == 1 ? "1 tab needs you" : String(format: "%d tabs need you", facts.needsYou)
            segments.append(Segment(kind: .needsYou, text: count, label: facts.summary ?? tabs, spoken: tabs))
        }
        if options.cpu {
            if let cpu = facts.cpu {
                let percent = Int((min(max(cpu, 0), 1) * 100).rounded())
                segments.append(
                    Segment(
                        kind: .cpu, text: String(format: "%d%%", percent), label: String(format: "CPU %d%%", percent),
                        spoken: String(format: "CPU %d percent", percent)))
            } else {
                segments.append(Segment(kind: .cpu, text: "—", label: "CPU —", spoken: "CPU not measured yet"))
            }
        }
        if options.memory {
            if let used = facts.memoryUsed {
                segments.append(
                    Segment(
                        kind: .memory, text: compact(Int64(clamping: used), binary: true),
                        label: "Memory used " + compact(Int64(clamping: used), binary: true),
                        spoken: "memory used " + spokenBytes(Int64(clamping: used), binary: true)))
            } else {
                segments.append(Segment(kind: .memory, text: "—", label: "Memory used —", spoken: "memory not measured yet"))
            }
        }
        if options.disk {
            if let free = facts.diskFree {
                segments.append(
                    Segment(
                        kind: .disk, text: compact(free, binary: false), label: "Disk available " + compact(free, binary: false),
                        spoken: "disk available " + spokenBytes(free, binary: false)))
            } else {
                segments.append(Segment(kind: .disk, text: "—", label: "Disk available —", spoken: "disk not read yet"))
            }
        }
        if options.usage, let gauge = facts.gauge {
            segments.append(usageSegment(gauge, now: now))
        }
        if options.working {
            let count = String(format: "%d", facts.working)
            let words = facts.working == 1 ? "1 agent working" : String(format: "%d agents working", facts.working)
            segments.append(Segment(kind: .working, text: count, label: words, spoken: words))
        }
        return segments
    }

    /// The gauge's figure: "62%", its age beside it once the figures are
    /// an hour old ("62% 3h"), "—" once its window has started again.
    package static func usageSegment(_ gauge: MenuBarUsage, now: Date = Date()) -> Segment {
        guard let used = gauge.usedPercent, let meter = gauge.meter else {
            return Segment(
                kind: .usage, text: "—", label: "\(gauge.provider): rolled over",
                spoken: "\(gauge.provider) usage: every window has started again since its figures")
        }
        let percent = Int(used.rounded())
        var text = String(format: "%d%%", percent)
        var label = String(format: "%@ %@ %d%% used", gauge.provider, meter, percent)
        var spoken = String(format: "%@ %@ limit %d percent used", gauge.provider, meter, percent)
        if let asOf = gauge.asOf {
            let seconds = now.timeIntervalSince(asOf)
            if seconds >= MenuBarUsage.oldAfter { text += " " + compactAge(seconds) }
            label += ", as of " + age(since: asOf, now: now)
            spoken += ", as of " + age(since: asOf, now: now)
        }
        return Segment(kind: .usage, text: text, label: label, spoken: spoken)
    }

    /// The tooltip: each figure's label, a line each.
    package static func tooltip(_ segments: [Segment]) -> String {
        (["Overterm"] + segments.map(\.label)).joined(separator: "\n")
    }

    /// The button's accessibility label: what each number is.
    package static func accessibilityLabel(_ segments: [Segment]) -> String {
        segments.isEmpty ? "Overterm" : "Overterm: " + segments.map(\.spoken).joined(separator: ", ")
    }

    /// The figures as plain text, " · " between: what a test reads, and
    /// what the button draws beside its symbols.
    package static func text(_ segments: [Segment]) -> String { segments.map(\.text).joined(separator: " · ") }

    // MARK: Words

    /// A size in a few characters: "820M", "4.2G", "110G", "1.2T".
    /// Memory in binary units, as Activity Monitor says it; disks in
    /// decimal, as Finder does.
    package static func compact(_ bytes: Int64, binary: Bool) -> String {
        let unit: Double = binary ? 1024 : 1000
        let value = Double(max(bytes, 0))
        let mega = value / (unit * unit)
        let giga = mega / unit
        let tera = giga / unit
        if giga < 1 { return String(format: "%.0fM", mega) }
        if giga < 10 { return String(format: "%.1fG", giga) }
        if tera < 1 { return String(format: "%.0fG", giga) }
        return String(format: "%.1fT", tera)
    }

    /// The same, said: "14 gigabytes".
    package static func spokenBytes(_ bytes: Int64, binary: Bool) -> String {
        let text = compact(bytes, binary: binary)
        guard let unit = text.last else { return text }
        let number = String(text.dropLast())
        switch unit {
        case "M": return number + " megabytes"
        case "G": return number + " gigabytes"
        default: return number + " terabytes"
        }
    }

    /// How long ago, in words: "just now", "12 min ago", "3 h ago", "2 d ago".
    package static func age(since date: Date, now: Date = Date()) -> String {
        let seconds = max(0, now.timeIntervalSince(date))
        if seconds < 60 { return "just now" }
        let minutes = Int(seconds / 60)
        if minutes < 60 { return String(format: "%d min ago", minutes) }
        let hours = minutes / 60
        if hours < 24 { return String(format: "%d h ago", hours) }
        return String(format: "%d d ago", hours / 24)
    }

    /// An age in the button's few characters: "3h", "2d".
    package static func compactAge(_ seconds: TimeInterval) -> String {
        let hours = Int(max(0, seconds) / 3600)
        return hours < 24 ? String(format: "%dh", hours) : String(format: "%dd", hours / 24)
    }
}
