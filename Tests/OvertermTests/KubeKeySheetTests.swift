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

/// `?` on the Kubernetes page: the keys grouped, generated from
/// `KubernetesKey` and the window's Kubernetes commands. Pure.
final class KubeKeySheetTests: XCTestCase {
    func testEveryKeyIsListedOnceInItsGroupInOrder() {
        let groups = KubeKeySheet.groups { _ in nil }
        XCTAssertEqual(groups.map(\.group), KubeKeyGroup.allCases, "every group, in order")
        let keys = groups.filter { $0.group != .window }.flatMap(\.rows).map(\.key)
        XCTAssertEqual(keys.sorted(), KubernetesKey.allCases.map(\.key).sorted(), "every key the page answers, each once")
        XCTAssertEqual(Set(keys).count, keys.count)
        for group in groups where group.group != .window {
            XCTAssertEqual(
                group.rows, KubernetesKey.allCases.filter { $0.group == group.group }.map { KubeKeySheet.Row(key: $0.key, title: $0.title) },
                "\(group.group): in KubernetesKey's order, with its own words")
        }
    }

    func testTheGroupsSayWhatTheKeysAre() {
        XCTAssertEqual(KubernetesKey.delete.group, .writes)
        XCTAssertEqual(KubernetesKey.debug.group, .writes)
        XCTAssertEqual(KubernetesKey.scaleTo.group, .writes)
        XCTAssertEqual(KubernetesKey.logs.group, .verbs)
        XCTAssertEqual(KubernetesKey.shell.group, .verbs)
        XCTAssertEqual(KubernetesKey.wide.group, .list)
        XCTAssertEqual(KubernetesKey.command.group, .navigation)
        XCTAssertEqual(KubernetesKey.help.group, .navigation)
        for section in KubeSection.allCases { XCTAssertEqual(KubernetesKey(rawValue: section.rawValue)?.group, .sections) }
        XCTAssertTrue(KubernetesKey.allCases.filter { $0.group == .writes }.allSatisfy { $0.section == nil })
    }

    func testTheWindowsCommandsWithTheirKeysAsBoundNow() {
        let commands = KubeKeySheet.windowCommands.map(\.id)
        XCTAssertTrue(commands.contains("kubernetes.page") && commands.contains("kubernetes.switch"), "\(commands)")
        XCTAssertTrue(commands.allSatisfy { $0.hasPrefix("kubernetes.") })
        let window =
            KubeKeySheet.groups { $0.id == "kubernetes.switch" ? "⌃⌥K" : $0.defaultKey.flatMap(KeyCombo.init)?.display }
            .first { $0.group == .window }?.rows ?? []
        XCTAssertTrue(window.contains(KubeKeySheet.Row(key: "⌥⌘J", title: "Kubernetes")), "\(window)")
        XCTAssertTrue(window.contains(KubeKeySheet.Row(key: "⌃⌥K", title: "Kubernetes Switcher")), "a rebound key, as it is now")
        XCTAssertTrue(window.contains(KubeKeySheet.Row(key: KubeKeySheet.unbound, title: "Terminal in Kubernetes Context…")), "unbound, said so")
    }

    func testWhatClosesItAndWhatGoesOn() {
        XCTAssertTrue(KubeKeySheet.closes("\u{1B}"))
        XCTAssertTrue(KubeKeySheet.closes("?"))
        XCTAssertFalse(KubeKeySheet.closes("x"))
        XCTAssertTrue(KubeKeySheet.passesThrough(":"))
        XCTAssertTrue(KubeKeySheet.passesThrough("/"))
        XCTAssertFalse(KubeKeySheet.passesThrough("⌫"))
    }

    // MARK: SET-G4

    /// Settings ▸ Keyboard Shortcuts lists the pages' own keys, read only:
    /// Docker's, Kubernetes' and Activity's tables, as their `?` reads
    /// them — never the window's commands, which are rows of their own.
    @MainActor func testThePagesOwnKeysAreListedInKeyboardShortcuts() {
        XCTAssertTrue(Set(KeySheet.pageKeys.map(\.page)).isSuperset(of: ["Docker", "Kubernetes", "Activity"]))
        let all = SettingsSection.pageKeyRows("")
        XCTAssertTrue(all.contains { $0.heading == "Docker page · The selection" && $0.rows.contains { $0.keys == "l" && $0.title == "Logs" } })
        XCTAssertTrue(all.contains { $0.heading.hasPrefix("Kubernetes page · ") && $0.rows.contains { $0.keys == KubernetesKey.cordon.key } })
        XCTAssertTrue(all.contains { $0.heading.hasPrefix("Activity page · ") })
        XCTAssertFalse(all.contains { $0.heading.hasSuffix(KubeKeyGroup.window.title) }, "the window's commands are KeyCommands' rows")
        XCTAssertEqual(
            all.filter { $0.heading.hasPrefix("Kubernetes page") }.reduce(0) { $0 + $1.rows.count },
            KubernetesKey.allCases.count, "every key of the table, once")
    }

    /// A search finds a page's key by its words or its page's name, and
    /// counts it among Keyboard Shortcuts' matches.
    @MainActor func testASearchFindsAPagesKeys() {
        let fake = KeySheet.PageKeys(page: "Fake") {
            [KeySheetGroup(title: "Keys in the list", rows: [KeySheetRow(key: "l", title: "Logs"), KeySheetRow(key: "y", title: "Inspect")])]
        }
        XCTAssertEqual(SettingsSection.pageKeyRows("", pages: [fake]).map(\.heading), ["Fake page · Keys in the list"])
        XCTAssertEqual(SettingsSection.pageKeyRows("inspect", pages: [fake]).first?.rows.map(\.keys), ["y"])
        XCTAssertEqual(SettingsSection.pageKeyRows("fake page", pages: [fake]).first?.rows.count, 2, "the page's name finds all its keys")
        XCTAssertEqual(SettingsSection.pageKeyRows("keyboard", pages: [fake]).first?.rows.count, 2, "the section's title too")
        XCTAssertTrue(SettingsSection.pageKeyRows("nothing like it", pages: [fake]).isEmpty)
        XCTAssertTrue(SettingsSection.shortcuts.matches("cordon"), "Kubernetes' u, found from Settings' search")
        XCTAssertGreaterThan(SettingsSection.shortcuts.matchCount("cordon"), 0)
    }
}
