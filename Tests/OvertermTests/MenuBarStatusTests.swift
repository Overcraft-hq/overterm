import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

/// The menu bar item's pure parts (`MenuBarStatus`, `MenuBarMenu`): the
/// button's figures from given facts and settings, the menu's sections and
/// rows, and how old a quota figure is said to be. The item itself is
/// never made in an isolated run, so no scenario sees it: these are its
/// checks.
final class MenuBarStatusTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 1_800_000_000)

    // MARK: Settings

    func testTheDefaultsChangeNothing() {
        let defaults = MenuBarOptions.from(
            string: { SettingsSchema.byKey[$0]?.defaultValue?.string ?? "" }, bool: { SettingsSchema.byKey[$0]?.defaultValue?.bool ?? false })
        XCTAssertEqual(defaults, MenuBarOptions())
        XCTAssertEqual(defaults.presence, .whileNeeded)
        XCTAssertFalse(defaults.showsNumbers)
        XCTAssertFalse(defaults.readsMeters, "nothing new is read by default")
        XCTAssertFalse(MenuBarStatus.isShown(defaults, needsYou: 0), "gone while nothing needs you, as before")
        XCTAssertTrue(MenuBarStatus.isShown(defaults, needsYou: 2))
        XCTAssertEqual(MenuBarStatus.segments(MenuBarFacts(needsYou: 2, cpu: 0.5), options: defaults).map(\.text), ["2"], "the count alone")
        XCTAssertTrue(MenuBarStatus.segments(MenuBarFacts(needsYou: 0, cpu: 0.5), options: defaults).isEmpty)
    }

    func testEveryKeyIsInTheSchema() {
        for key in [
            MenuBarOptions.presenceKey, MenuBarOptions.cpuKey, MenuBarOptions.memoryKey, MenuBarOptions.diskKey, MenuBarOptions.usageKey,
            MenuBarOptions.workingKey,
        ] {
            let spec = SettingsSchema.byKey[key]
            XCTAssertNotNil(spec, key)
            XCTAssertEqual(spec?.section, .general, key)
            XCTAssertEqual(spec?.group, "Menu Bar", key)
            XCTAssertTrue(key.hasPrefix(MenuBarOptions.keyPrefix), key)
        }
        for presence in MenuBarOptions.Presence.allCases {
            XCTAssertNil(SettingsSchema.byKey[MenuBarOptions.presenceKey]?.problem(with: .string(presence.rawValue)), presence.rawValue)
        }
    }

    func testPresence() {
        XCTAssertTrue(MenuBarStatus.isShown(MenuBarOptions(presence: .always), needsYou: 0))
        XCTAssertFalse(MenuBarStatus.isShown(MenuBarOptions(presence: .never), needsYou: 5))
        XCTAssertEqual(MenuBarStatus.icon(needsYou: 0), "tray")
        XCTAssertEqual(MenuBarStatus.icon(needsYou: 1), "tray.full")
    }

    // MARK: The button

    func testTheButtonsFiguresInTheirOrder() {
        let options = MenuBarOptions(presence: .always, cpu: true, memory: true, disk: true, usage: true, working: true)
        XCTAssertTrue(options.readsMeters)
        let facts = MenuBarFacts(
            needsYou: 1, cpu: 0.234, memoryUsed: 14 << 30, diskFree: 110_000_000_000,
            gauge: MenuBarUsage(provider: "Claude", meter: "5-hour", usedPercent: 61.6, asOf: now.addingTimeInterval(-600)), working: 2)
        let segments = MenuBarStatus.segments(facts, options: options, now: now)
        XCTAssertEqual(segments.map(\.kind), [.needsYou, .cpu, .memory, .disk, .usage, .working])
        XCTAssertEqual(MenuBarStatus.text(segments), "1 · 23% · 14G · 110G · 62% · 2")
        XCTAssertEqual(segments.map(\.symbol), [nil, "cpu", "memorychip", "internaldrive", "gauge.with.needle", "hammer"])
        let label = MenuBarStatus.accessibilityLabel(segments)
        XCTAssertEqual(
            label,
            "Overterm: 1 tab needs you, CPU 23 percent, memory used 14 gigabytes, disk available 110 gigabytes, Claude 5-hour limit 62 percent used, as of 10 min ago, 2 agents working"
        )
        XCTAssertTrue(MenuBarStatus.tooltip(segments).contains("Disk available 110G"))
        let summarised = MenuBarStatus.segments(MenuBarFacts(needsYou: 2, summary: "1 waiting · 1 failed"), options: options, now: now)
        XCTAssertEqual(summarised.first?.label, "1 waiting · 1 failed", "the tooltip says what waits in AttentionSummary's words")
    }

    func testAFigureNotMeasuredIsADashNeverZero() {
        let options = MenuBarOptions(cpu: true, memory: true, disk: true)
        let segments = MenuBarStatus.segments(MenuBarFacts(), options: options, now: now)
        XCTAssertEqual(MenuBarStatus.text(segments), "— · — · —")
        XCTAssertEqual(segments.first?.spoken, "CPU not measured yet")
    }

    func testTheGaugeSaysItsAgeOnceOldAndNothingOnceRolledOver() {
        let options = MenuBarOptions(usage: true)
        let fresh = MenuBarUsage(provider: "Codex", meter: "5-hour", usedPercent: 40, asOf: now.addingTimeInterval(-1_800))
        XCTAssertEqual(MenuBarStatus.text(MenuBarStatus.segments(MenuBarFacts(gauge: fresh), options: options, now: now)), "40%")
        let old = MenuBarUsage(provider: "Codex", meter: "5-hour", usedPercent: 40, asOf: now.addingTimeInterval(-3 * 3_600 - 60))
        let oldSegment = MenuBarStatus.usageSegment(old, now: now)
        XCTAssertEqual(oldSegment.text, "40% 3h")
        XCTAssertTrue(oldSegment.spoken.hasSuffix("as of 3 h ago"))
        let rolled = MenuBarUsage(provider: "Claude", meter: nil, usedPercent: nil, asOf: now.addingTimeInterval(-9 * 3_600))
        let rolledSegment = MenuBarStatus.usageSegment(rolled, now: now)
        XCTAssertEqual(rolledSegment.text, "—", "never a stale percentage as current")
        XCTAssertFalse(rolledSegment.spoken.contains("%"))
        XCTAssertTrue(
            MenuBarStatus.segments(MenuBarFacts(gauge: nil), options: options, now: now).isEmpty, "no agent wrote a limit: nothing")
    }

    func testCompactSizes() {
        XCTAssertEqual(MenuBarStatus.compact(820_000_000, binary: false), "820M")
        XCTAssertEqual(MenuBarStatus.compact(4_200_000_000, binary: false), "4.2G")
        XCTAssertEqual(MenuBarStatus.compact(110_000_000_000, binary: false), "110G")
        XCTAssertEqual(MenuBarStatus.compact(1_200_000_000_000, binary: false), "1.2T")
        XCTAssertEqual(MenuBarStatus.compact(16 << 30, binary: true), "16G")
        XCTAssertEqual(MenuBarStatus.compact(-5, binary: true), "0M")
        XCTAssertEqual(MenuBarStatus.spokenBytes(16 << 30, binary: true), "16 gigabytes")
    }

    func testAgesInWords() {
        XCTAssertEqual(MenuBarStatus.age(since: now.addingTimeInterval(-20), now: now), "just now")
        XCTAssertEqual(MenuBarStatus.age(since: now.addingTimeInterval(-12 * 60), now: now), "12 min ago")
        XCTAssertEqual(MenuBarStatus.age(since: now.addingTimeInterval(-3 * 3_600), now: now), "3 h ago")
        XCTAssertEqual(MenuBarStatus.age(since: now.addingTimeInterval(-50 * 3_600), now: now), "2 d ago")
        XCTAssertEqual(MenuBarStatus.age(since: now.addingTimeInterval(60), now: now), "just now", "a clock ahead is never negative")
        XCTAssertEqual(MenuBarStatus.compactAge(26 * 3_600), "1d")
    }

    // MARK: The menu

    private func input() -> MenuBarMenu.Input {
        var input = MenuBarMenu.Input()
        input.waiting = [
            MenuBarMenu.WaitingTab(
                id: UUID(uuidString: "00000000-0000-0000-0000-000000000001")!, title: "api", mark: .waiting, agent: "Claude", window: "Window 2",
                waitingSince: now.addingTimeInterval(-240)),
            MenuBarMenu.WaitingTab(id: UUID(uuidString: "00000000-0000-0000-0000-000000000002")!, title: "web", mark: .failed),
        ]
        input.summary = AttentionSummary(waiting: 1, failed: 1).text
        input.cpu = 0.42
        input.memoryUsed = 14 << 30
        input.memoryTotal = 32 << 30
        input.volumes = [
            MenuBarMenu.Volume(name: "Macintosh HD", free: 110_000_000_000, isHome: true, low: false),
            MenuBarMenu.Volume(name: "Fast", free: 900_000_000_000, isHome: false, low: false),
            MenuBarMenu.Volume(name: "Scratch", free: 4_000_000_000, isHome: false, low: true),
        ]
        input.working = 2
        input.waitingAgents = 1
        input.usage = [
            MenuBarUsage(provider: "Claude", meter: "5-hour", usedPercent: 62, asOf: now.addingTimeInterval(-720), resets: "resets in 2 h", spentToday: 12.4),
            MenuBarUsage(provider: "Codex", meter: nil, usedPercent: nil, asOf: now.addingTimeInterval(-8 * 3_600)),
        ]
        input.listening = 3
        input.containers = nil
        input.forwards = 0
        return input
    }

    func testTheMenusSections() {
        let menu = MenuBarMenu.make(input(), now: now)
        XCTAssertEqual(menu.sections.map(\.title), ["Needs You — 1 waiting · 1 failed", "This Mac", "Agents", "Clipboard History", nil])
        let needs = menu.sections[0].rows
        XCTAssertEqual(needs.map(\.title), ["api", "web", "Open Inbox"])
        XCTAssertEqual(needs[0].detail, "Claude · Window 2 · waiting 4 min")
        XCTAssertEqual(needs[0].action, .tab(UUID(uuidString: "00000000-0000-0000-0000-000000000001")!))
        XCTAssertEqual(needs[1].detail, "failed")
        XCTAssertEqual(needs.last?.action, .inbox)
        let mac = menu.sections[1].rows.map(\.title)
        XCTAssertEqual(
            mac,
            [
                "CPU 42%", "Memory 14G used of 32G", "Macintosh HD: 110G available", "Scratch: 4.0G available", "3 ports listening in your tabs",
                "Open Activity", "Open Disk",
            ], "another volume only while low; nothing said of what wasn't loaded")
        let agents = menu.sections[2].rows
        XCTAssertEqual(agents.map(\.title), ["2 working · 1 waiting", "Claude — 5-hour 62% used", "Codex — rolled over", "Today ≈ $12.40", "Open Usage"])
        XCTAssertEqual(agents[1].detail, "as of 12 min ago · resets in 2 h")
        XCTAssertEqual(agents[2].detail, "every window has started again since its figures · as of 8 h ago")
        XCTAssertEqual(menu.sections[3].rows.map(\.title), ["Off", "Turn On…"])
        XCTAssertEqual(menu.sections[3].rows.last?.action, .clipboardSettings, "turned on on the page, never from the menu")
        XCTAssertEqual(menu.sections[4].rows.map(\.action), [.newWindow, .settings])
    }

    func testAQuietMenu() {
        var quiet = MenuBarMenu.Input()
        quiet.clipboardOn = true
        let menu = MenuBarMenu.make(quiet, now: now)
        XCTAssertEqual(menu.sections[0].title, "Needs You")
        XCTAssertEqual(menu.sections[0].rows.map(\.title), ["Nothing needs you", "Open Inbox"])
        XCTAssertNil(menu.sections[0].rows[0].action, "a line that only says something")
        XCTAssertEqual(menu.sections[1].rows.prefix(3).map(\.title), ["CPU —", "Memory —", "Disk —"])
        XCTAssertEqual(menu.sections[2].rows.map(\.title), ["0 working · 0 waiting", "Open Usage"])
        XCTAssertEqual(menu.sections[3].rows.map(\.title), ["On", "Open Clipboard History"])
    }

    func testManyWaitingTabsPointAtTheInbox() {
        var many = MenuBarMenu.Input()
        many.waiting = (0..<11).map { MenuBarMenu.WaitingTab(id: UUID(), title: "tab \($0)", mark: .done) }
        many.summary = AttentionSummary(finished: 11).text
        let rows = MenuBarMenu.make(many, now: now).sections[0].rows
        XCTAssertEqual(rows.count, MenuBarMenu.waitingShown + 2)
        XCTAssertEqual(rows[MenuBarMenu.waitingShown].title, "3 more in the Inbox")
        XCTAssertEqual(rows[MenuBarMenu.waitingShown].action, .inbox)
    }

    /// The figures' bars, their colours and what VoiceOver says; the
    /// Inbox's count; a symbol on every action.
    func testTheMenusBarsBadgeAndSymbols() {
        var figures = input()
        figures.memoryTotal = 16 << 30
        figures.memoryUsed = 12 << 30
        figures.pressure = "warning"
        figures.volumes = [
            MenuBarMenu.Volume(name: "Macintosh HD", free: 25_000_000_000, isHome: true, low: false, total: 100_000_000_000),
            MenuBarMenu.Volume(name: "Scratch", free: 4_000_000_000, isHome: false, low: true, total: 8_000_000_000),
        ]
        figures.usage[0].usedPercent = 93
        let menu = MenuBarMenu.make(figures, now: now)
        let mac = Dictionary(uniqueKeysWithValues: menu.sections[1].rows.map { ($0.id, $0) })
        XCTAssertEqual(mac["mac.cpu"]?.meter, MenuBarMenu.Meter(fraction: 0.42, level: .normal))
        XCTAssertEqual(mac["mac.memory"]?.meter, MenuBarMenu.Meter(fraction: 0.75, level: .warning), "coloured by pressure, not by the share")
        XCTAssertEqual(mac["mac.volume.Macintosh HD"]?.meter, MenuBarMenu.Meter(fraction: 0.75, level: .normal), "how full")
        XCTAssertEqual(mac["mac.volume.Scratch"]?.meter?.level, .critical, "low is red")
        XCTAssertNil(mac["mac.listening"]?.meter, "a count has no whole")
        XCTAssertTrue(mac["mac.memory"]?.detailWarns == true && mac["mac.volume.Scratch"]?.detailWarns == true)
        XCTAssertFalse(menu.sections[2].rows[1].detailWarns, "a quota's age is no warning")
        XCTAssertEqual(mac["mac.memory"]?.spoken, "Memory 12G used of 16G, Memory pressure: warning, 75 percent")
        let claude = menu.sections[2].rows[1]
        XCTAssertEqual(claude.meter?.level, .critical)
        XCTAssertNil(menu.sections[2].rows[2].meter, "rolled over: no figure, no bar")
        XCTAssertEqual(menu.sections[0].rows.last?.badge, 2, "the Inbox says how many")
        XCTAssertEqual(menu.sections[0].rows.last?.symbol, "tray.full")
        let actions = menu.sections.flatMap(\.rows).filter { $0.action != nil }
        XCTAssertTrue(actions.allSatisfy { $0.symbol != nil }, "\(actions.filter { $0.symbol == nil }.map(\.title))")
        var quiet = MenuBarMenu.Input()
        quiet.cpu = 0.95
        let calm = MenuBarMenu.make(quiet, now: now)
        XCTAssertNil(calm.sections[0].rows.last?.badge, "nothing waits: no count")
        XCTAssertEqual(calm.sections[1].rows[0].meter?.level, .critical)
        XCTAssertNil(calm.sections[1].rows[1].meter, "memory unknown: no bar")
        XCTAssertEqual(MenuBarMenu.Meter(fraction: 1.7).fraction, 1)
        XCTAssertEqual(MenuBarMenu.Meter(fraction: .nan).fraction, 0)
        XCTAssertEqual(MenuBarMenu.Meter.level(of: 0.75, warning: 0.75, critical: 0.9), .warning)
    }

    func testAnOpenMenuKeepsItsShapeAsFiguresMove() {
        var first = input()
        let before = MenuBarMenu.make(first, now: now)
        first.cpu = 0.9
        let after = MenuBarMenu.make(first, now: now)
        XCTAssertEqual(before.shape, after.shape, "a new reading updates rows in place")
        XCTAssertNotEqual(before, after)
    }
}
