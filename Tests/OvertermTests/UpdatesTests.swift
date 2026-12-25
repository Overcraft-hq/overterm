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

final class UpdatesTests: XCTestCase {
    func testVersionsCompareAsNumbers() {
        XCTAssertTrue(UpdateChecker.isNewer("1.10.0", than: "1.9.3"))
        XCTAssertTrue(UpdateChecker.isNewer("2.0.0", than: "1.99.99"))
        XCTAssertTrue(UpdateChecker.isNewer("1.14.1", than: "1.14.0"))
        XCTAssertFalse(UpdateChecker.isNewer("1.14.0", than: "1.14.0"))
        XCTAssertFalse(UpdateChecker.isNewer("1.9.0", than: "1.10.0"))
    }

    func testLatestReleaseParses() throws {
        let data = Data(
            #"{"tag_name":"v1.15.0","html_url":"https://github.com/Overcraft-hq/overterm/releases/tag/v1.15.0","assets":[{"name":"notes.txt"},{"name":"Overterm-1.15.0.dmg"}]}"#
                .utf8)
        let release = try UpdateChecker.parse(latest: data)
        XCTAssertEqual(release.version, "1.15.0")
        XCTAssertEqual(release.dmgName, "Overterm-1.15.0.dmg")
        XCTAssertEqual(release.url?.lastPathComponent, "v1.15.0")
    }

    func testAVersionsChangelogEntry() {
        let text = """
            # Changelog

            Preamble.

            ## 1.14.0 — 2026-09-26

            - settings: Keyboard Shortcuts
            - diff: something

            ## 1.13.0 — 2026-09-26

            - settings: Agents
            """
        XCTAssertEqual(Changelog.entry(for: "1.14.0", in: text), ["settings: Keyboard Shortcuts", "diff: something"])
        XCTAssertEqual(Changelog.entry(for: "1.13.0", in: text), ["settings: Agents"])
        XCTAssertEqual(Changelog.entry(for: "9.9.9", in: text), [])
    }

    // MARK: What's new (SET-G2, onboarding 7.9)

    private let changelog = """
        # Changelog

        ## 1.6.9 — 2026-11-28

        - this one
        - and more

        ## 1.6.8 — 2026-11-26

        - skipped

        ## 1.6.7 — 2026-11-20

        ## 1.6.6 — 2026-11-18

        - skipped too

        ## 1.6.5 — 2026-11-10

        - ran before
        """

    func testEntriesAfterTheLastRunThroughThisOne() {
        let since = Changelog.entries(after: "1.6.5", through: "1.6.9", in: changelog)
        XCTAssertEqual(since.map(\.version), ["1.6.9", "1.6.8", "1.6.6"], "newest first; one with no lines left out")
        XCTAssertEqual(since.first?.lines, ["this one", "and more"])
        XCTAssertEqual(Changelog.entries(after: "1.6.8", through: "1.6.9", in: changelog).map(\.version), ["1.6.9"])
        XCTAssertEqual(Changelog.entries(after: "1.6.6", through: "1.6.8", in: changelog).map(\.version), ["1.6.8"], "nothing past this one")
    }

    func testEntriesAfterAVersionTheFileDoesntName() {
        XCTAssertEqual(Changelog.entries(after: "1.6.4", through: "1.6.9", in: changelog).map(\.version), ["1.6.9", "1.6.8", "1.6.6", "1.6.5"])
        XCTAssertEqual(Changelog.entries(after: "1.0.0", through: "1.6.9", in: changelog).count, 4)
        XCTAssertEqual(Changelog.entries(after: nil, through: "1.6.9", in: changelog).map(\.version), ["1.6.9"], "none remembered: this one's alone")
    }

    func testNoEntries() {
        XCTAssertEqual(Changelog.entries(after: "1.6.9", through: "1.6.9", in: changelog), [], "the same version")
        XCTAssertEqual(Changelog.entries(after: "1.7.0", through: "1.6.9", in: changelog), [], "an older one run after a newer")
        XCTAssertEqual(Changelog.entries(after: "1.6.5", through: "1.6.9", in: "# Changelog\n"), [])
        XCTAssertEqual(Changelog.entries(after: nil, through: "2.0.0", in: changelog), [], "this version not in the file")
    }

    func testTheChipOnlyAfterAnUpdateWithSomethingToSay() {
        func chip(_ launch: FirstRun.Launch, seen: String? = nil, text: String? = nil, enabled: Bool = true) -> String? {
            UpdateChecker.whatsNew(launch: launch, seen: seen, changelog: text ?? changelog, current: "1.6.9", enabled: enabled)
        }
        XCTAssertEqual(chip(.upgraded(from: "1.6.5")), "1.6.9")
        XCTAssertEqual(chip(.upgraded(from: "1.6.8")), "1.6.9", "after a patch version too (D-15)")
        XCTAssertEqual(chip(.upgraded(from: nil)), "1.6.9", "an update from before the key")
        XCTAssertNil(chip(.fresh), "a new install says nothing")
        XCTAssertNil(chip(.same))
        XCTAssertNil(chip(.upgraded(from: "1.7.0")), "an older one run after a newer")
        XCTAssertNil(chip(.upgraded(from: "1.6.5"), enabled: false), "updates.whatsNew off")
        XCTAssertNil(chip(.upgraded(from: "1.6.5"), seen: "1.6.9"), "opened or put away once")
        XCTAssertEqual(chip(.upgraded(from: "1.6.5"), seen: "1.6.8"), "1.6.9", "an older version's seen says nothing of this one")
        XCTAssertNil(chip(.upgraded(from: "1.6.8"), text: "# Changelog\n"), "no lines since the last run")
        XCTAssertNil(UpdateChecker.whatsNew(launch: .upgraded(from: "1.6.5"), seen: nil, changelog: nil, current: "1.6.9", enabled: true), "no changelog")
    }

    @MainActor
    func testTheChipUntilPutAwayAndAboutsVersions() throws {
        let suite = "overterm.tests.whatsNew.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let checker = UpdateChecker()
        let current = checker.currentVersion
        try XCTSkipUnless(UpdateChecker.isNewer(current, than: "1.6.2"), "the test bundle's version \(current) is not past 1.6.2")
        let text = "## \(current) — today\n\n- this one\n\n## 1.6.2 — then\n\n- skipped\n\n## 1.6.1 — before\n\n- ran before\n"

        checker.noteLaunch(.fresh, changelog: text, enabled: true, defaults: defaults)
        XCTAssertNil(checker.whatsNew, "a fresh install: nothing")
        XCTAssertEqual(checker.changes.map(\.version), [current], "About: this version's alone")
        checker.noteLaunch(.upgraded(from: "1.6.1"), changelog: text, enabled: true, defaults: defaults)
        XCTAssertEqual(checker.whatsNew, current)
        XCTAssertEqual(checker.changes.map(\.version), [current, "1.6.2"], "About: the versions skipped too")
        XCTAssertNil(defaults.string(forKey: UpdateChecker.whatsNewSeenKey), "nothing written until it is opened or put away")
        checker.dismissWhatsNew(defaults: defaults)
        XCTAssertNil(checker.whatsNew)
        XCTAssertEqual(defaults.string(forKey: UpdateChecker.whatsNewSeenKey), current)
        XCTAssertEqual(checker.changes.map(\.version), [current, "1.6.2"], "About still lists them")
        checker.noteLaunch(.upgraded(from: "1.6.1"), changelog: text, enabled: true, defaults: defaults)
        XCTAssertNil(checker.whatsNew, "not again for this version")
        checker.noteLaunch(.upgraded(from: nil), changelog: text, enabled: true, defaults: defaults)
        XCTAssertEqual(checker.changes.map(\.version), [current], "none remembered: this version's alone")
    }

    /// Quit with the chip neither opened nor put away: it is there at the
    /// next launch (`.same`), About still listing the versions skipped.
    @MainActor
    func testTheChipWaitsThroughTheNextLaunch() throws {
        let suite = "overterm.tests.whatsNewFrom.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let checker = UpdateChecker()
        let current = checker.currentVersion
        try XCTSkipUnless(UpdateChecker.isNewer(current, than: "1.6.2"), "the test bundle's version \(current) is not past 1.6.2")
        let text = "## \(current) — today\n\n- this one\n\n## 1.6.2 — then\n\n- skipped\n\n## 1.6.1 — before\n\n- ran before\n"

        checker.noteLaunch(.upgraded(from: "1.6.1"), changelog: text, enabled: true, defaults: defaults)
        XCTAssertEqual(checker.whatsNew, current)
        XCTAssertEqual(defaults.string(forKey: UpdateChecker.whatsNewFromKey), "1.6.1", "the version it came from, kept")
        // Quit and launched again: the same version.
        let next = UpdateChecker()
        next.noteLaunch(.same, changelog: text, enabled: true, defaults: defaults)
        XCTAssertEqual(next.whatsNew, current, "still there")
        XCTAssertEqual(next.changes.map(\.version), [current, "1.6.2"], "About and Help ▸ What's New list the skipped versions")
        next.dismissWhatsNew(defaults: defaults)
        let after = UpdateChecker()
        after.noteLaunch(.same, changelog: text, enabled: true, defaults: defaults)
        XCTAssertNil(after.whatsNew, "put away: gone for this version")
        XCTAssertEqual(after.changes.map(\.version), [current, "1.6.2"])
        after.noteLaunch(.fresh, changelog: text, enabled: true, defaults: defaults)
        XCTAssertNil(defaults.string(forKey: UpdateChecker.whatsNewFromKey), "a fresh install keeps none")
    }

    func testTheVersionAnUpdateCameFrom() {
        func from(_ launch: FirstRun.Launch, remembered: String? = nil, seen: String? = nil, current: String? = nil) -> String? {
            UpdateChecker.pendingFrom(launch: launch, remembered: remembered, seen: seen, current: current)
        }
        XCTAssertNil(from(.fresh, remembered: "1.6.1"))
        XCTAssertNil(from(.same), "no update known")
        XCTAssertEqual(from(.same, remembered: "1.6.1"), "1.6.1", "a later launch keeps it")
        XCTAssertEqual(from(.upgraded(from: "1.6.5")), "1.6.5")
        XCTAssertEqual(from(.upgraded(from: nil), remembered: "1.6.1"), "", "from before the keys: none known")
        XCTAssertEqual(
            from(.upgraded(from: "1.6.8"), remembered: "1.6.5", seen: "1.6.5"), "1.6.5",
            "1.6.8's chip never opened: the versions since 1.6.5 still unsaid")
        XCTAssertEqual(from(.upgraded(from: "1.6.8"), remembered: "1.6.5", seen: "1.6.8"), "1.6.8", "1.6.8's seen: from there")
        XCTAssertEqual(from(.upgraded(from: "1.6.5"), remembered: "1.6.8", seen: nil), "1.6.5", "a newer one remembered: the update's own")
        XCTAssertEqual(
            from(.upgraded(from: "1.6.9"), remembered: "1.6.5", seen: "1.6.5", current: "1.6.10"), "1.6.5",
            "forward over an unopened chip: the versions since 1.6.5")
        XCTAssertEqual(
            from(.upgraded(from: "1.6.9"), remembered: "1.6.5", seen: "1.6.5", current: "1.6.8"), "1.6.9",
            "1.6.8 run after 1.6.9: the update's own, nothing to list")
        XCTAssertNil(
            UpdateChecker.whatsNew(
                from: from(.upgraded(from: "1.6.9"), remembered: "1.6.5", seen: "1.6.5", current: "1.6.8"), seen: "1.6.5", changelog: changelog,
                current: "1.6.8", enabled: true), "no chip going back")
        XCTAssertEqual(
            UpdateChecker.whatsNew(from: "", seen: nil, changelog: changelog, current: "1.6.9", enabled: true), "1.6.9", "none known: this version's lines")
        XCTAssertNil(UpdateChecker.whatsNew(from: nil, seen: nil, changelog: changelog, current: "1.6.9", enabled: true))
    }

    @MainActor
    func testTheKeysOnboardingWrites() {
        XCTAssertEqual(UpdateChecker.whatsNewSeenKey, "onboarding.whatsNewSeen")
        XCTAssertEqual(UpdateChecker.whatsNewFromKey, "onboarding.whatsNewFrom")
        XCTAssertEqual(FirstRun.formerLastRunVersionKey, "app.lastVersionRun")
    }

    // MARK: Without gh, and with Homebrew (SET-U12)

    func testGhMissingOrSignedOutIsToldApartFromOtherFailures() {
        XCTAssertEqual(UpdateChecker.ghProblem(for: GitHub.Failure.notInstalled), .missing)
        XCTAssertEqual(UpdateChecker.ghProblem(for: GitHub.Failure.failed(GitHub.message(for: "please run:  gh auth login"))), .signedOut)
        XCTAssertNil(UpdateChecker.ghProblem(for: GitHub.Failure.failed("HTTP 500")))
        XCTAssertNil(UpdateChecker.ghProblem(for: CocoaError(.fileReadCorruptFile)))
        XCTAssertTrue(UpdateChecker.ghSaid(.missing).contains("brew install gh"))
        XCTAssertTrue(UpdateChecker.ghSaid(.signedOut).contains("gh auth login"))
    }

    func testAHomebrewInstallIsFoundByItsCaskroom() {
        XCTAssertEqual(UpdateChecker.caskroom { $0 == "/usr/local/Caskroom/overterm" }, "/usr/local/Caskroom/overterm")
        XCTAssertEqual(UpdateChecker.caskroom { _ in true }, "/opt/homebrew/Caskroom/overterm", "Apple silicon's prefix first")
        XCTAssertNil(UpdateChecker.caskroom { _ in false })
        XCTAssertEqual(UpdateChecker.brewUpgrade, "brew upgrade --cask overterm")
    }

    /// The cask installed and another copy running: only the cask's own app
    /// is offered its upgrade.
    func testOnlyTheCasksOwnAppIsSaidInstalledWithHomebrew() {
        let cask = "/opt/homebrew/Caskroom/overterm"
        XCTAssertTrue(UpdateChecker.isCaskApp("/Applications/Overterm.app", caskroom: cask, home: "/Users/me"))
        XCTAssertTrue(UpdateChecker.isCaskApp("/Users/me/Applications/Overterm.app", caskroom: cask, home: "/Users/me"))
        XCTAssertTrue(UpdateChecker.isCaskApp(cask + "/1.6.3/Overterm.app", caskroom: cask, home: "/Users/me"))
        XCTAssertFalse(UpdateChecker.isCaskApp("/Users/me/Downloads/Overterm.app", caskroom: cask, home: "/Users/me"))
        XCTAssertFalse(UpdateChecker.isCaskApp("/Applications/Overterm Dev.app", caskroom: cask, home: "/Users/me"))
        XCTAssertFalse(UpdateChecker.isCaskApp("/opt/homebrew/Caskroom/overterm-dev/1/Overterm.app", caskroom: cask, home: "/Users/me"))
    }

    @MainActor func testAScenariosCaskroomStandsInForTheMacs() {
        let updates = UpdateChecker.shared
        updates.caskroomOverride = "/opt/homebrew/Caskroom/overterm"
        XCTAssertEqual(updates.homebrewCask, "/opt/homebrew/Caskroom/overterm")
        updates.caskroomOverride = nil
    }

    /// gh installed since a check said it was missing: About stops saying so.
    func testGhInstalledSinceTheCheckIsNoLongerSaidMissing() {
        XCTAssertEqual(UpdateChecker.ghProblem(last: nil, installed: false), .missing)
        XCTAssertNil(UpdateChecker.ghProblem(last: .missing, installed: true))
        XCTAssertEqual(UpdateChecker.ghProblem(last: .signedOut, installed: true), .signedOut)
        XCTAssertNil(UpdateChecker.ghProblem(last: nil, installed: true))
    }

    /// A failed check is said once: beside the switch while gh's problem is
    /// there now, in red once it isn't — gh installed since the check that
    /// failed for want of it shows that failure again, not nothing.
    func testAFailureIsSaidInRedOnlyWhenGhsProblemIsntSaidBesideTheSwitch() {
        let message = "gh isn't installed"
        let installedSince = UpdateChecker.ghProblem(last: .missing, installed: true)
        XCTAssertEqual(UpdateChecker.failureSaid(message, problemNow: installedSince), message)
        XCTAssertNil(UpdateChecker.failureSaid(message, problemNow: UpdateChecker.ghProblem(last: .missing, installed: false)))
        XCTAssertNil(UpdateChecker.failureSaid(message, problemNow: .signedOut))
    }

    /// A download that fails because gh is signed out says so as a check
    /// would — beside the switch, once — not only in red.
    @MainActor func testADownloadFailingOnGhSaysGhsProblem() async throws {
        let scratch = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-updates-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: true)
        defer {
            GitHub.executableOverride = nil
            try? FileManager.default.removeItem(at: scratch)
        }
        let gh = scratch.appendingPathComponent("gh.sh")
        try "#!/bin/sh\necho 'To get started with GitHub CLI, please run:  gh auth login' >&2\nexit 4\n"
            .write(to: gh, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: gh.path)
        GitHub.executableOverride = gh
        let updates = UpdateChecker.shared
        await updates.download(UpdateChecker.Release(version: "99.0.0", url: nil, dmgName: nil), into: scratch)
        guard case .failed = updates.state else { return XCTFail("\(updates.state)") }
        XCTAssertEqual(updates.ghProblem, .signedOut)
    }

    // MARK: The download's SHA-256 (SET-G3)

    /// The release's SHA-256: GitHub's digest of the DMG first, else the
    /// line the release notes carry; neither, none.
    func testTheReleasesDigestIsRead() throws {
        let hex = String(repeating: "ab", count: 32)
        let other = String(repeating: "cd", count: 32)
        let asset = try UpdateChecker.parse(
            latest: Data(
                #"{"tag_name":"v1.7.0","assets":[{"name":"Overterm-1.7.0.dmg","digest":"sha256:\#(hex.uppercased())"}],"body":"SHA-256 `Overterm-1.7.0.dmg`: `\#(other)`"}"#
                    .utf8))
        XCTAssertEqual(asset.dmgDigest, hex, "the asset's digest wins, lowercased")
        let notes = try UpdateChecker.parse(
            latest: Data(
                #"{"tag_name":"v1.7.0","assets":[{"name":"Overterm-1.7.0.dmg","digest":null}],"body":"Notes\nSHA-256 `Overterm-1.7.0.dmg`: `\#(other)`\n"}"#.utf8))
        XCTAssertEqual(notes.dmgDigest, other)
        let none = try UpdateChecker.parse(latest: Data(#"{"tag_name":"v1.7.0","assets":[{"name":"Overterm-1.7.0.dmg"}]}"#.utf8))
        XCTAssertNil(none.dmgDigest)
        XCTAssertNil(UpdateChecker.notesDigest("SHA-256 `Other.dmg`: `\(other)`", name: "Overterm-1.7.0.dmg"), "another file's line")
        XCTAssertNil(UpdateChecker.sha256Hex("xyz"))
    }

    /// A file's SHA-256 against the release's: the same opens, another is
    /// refused and said, none published opens said unchecked.
    func testADownloadIsCheckedAgainstTheRelease() throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-dmg-\(UUID().uuidString).dmg")
        try Data("dmg".utf8).write(to: file)
        defer { try? FileManager.default.removeItem(at: file) }
        // `printf dmg | shasum -a 256`
        let digest = "00cbbd0ddbda2762798f7009838ed34ca1f12b93965813c7df22943bc62166d1"
        XCTAssertEqual(UpdateChecker.verify(file, expected: digest), .matched)
        XCTAssertEqual(UpdateChecker.verify(file, expected: String(repeating: "0", count: 64)), .mismatched(found: digest))
        XCTAssertEqual(UpdateChecker.verify(file, expected: nil), .unpublished)
        XCTAssertEqual(UpdateChecker.verify(file.appendingPathExtension("gone"), expected: digest), .unreadable)
        XCTAssertNil(UpdateChecker.refusal(.matched, name: "a.dmg"))
        XCTAssertNil(UpdateChecker.refusal(.unpublished, name: "a.dmg"))
        XCTAssertEqual(UpdateChecker.refusal(.mismatched(found: digest), name: "a.dmg")?.contains("removed, not opened"), true)
        XCTAssertTrue(UpdateChecker.downloadedText("a.dmg", check: .matched).contains("matches the release's"))
        XCTAssertTrue(UpdateChecker.downloadedText("a.dmg", check: .unpublished).contains("wasn't checked"))
    }

    /// A download whose SHA-256 isn't the release's is removed, never
    /// opened, and said.
    @MainActor func testAMismatchedDownloadIsRemoved() async throws {
        let scratch = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-updates-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: true)
        defer {
            GitHub.executableOverride = nil
            try? FileManager.default.removeItem(at: scratch)
        }
        let gh = scratch.appendingPathComponent("gh.sh")
        try "#!/bin/sh\nprev=\nfor a; do [ \"$prev\" = -D ] && dir=\"$a\"; prev=\"$a\"; done\nprintf dmg > \"$dir/Overterm-99.0.0.dmg\"\n"
            .write(to: gh, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: gh.path)
        GitHub.executableOverride = gh
        let updates = UpdateChecker.shared
        let release = UpdateChecker.Release(version: "99.0.0", url: nil, dmgName: nil, dmgDigest: String(repeating: "0", count: 64))
        await updates.download(release, into: scratch)
        guard case .failed(let message) = updates.state else { return XCTFail("\(updates.state)") }
        XCTAssertTrue(message.contains("removed, not opened"), message)
        XCTAssertFalse(FileManager.default.fileExists(atPath: scratch.appendingPathComponent("Overterm-99.0.0.dmg").path))
        guard case .mismatched = updates.downloadCheck else { return XCTFail(String(describing: updates.downloadCheck)) }
    }

    // MARK: Installed under the running app

    func testANewerBundleUnderTheRunningApp() {
        func build(_ version: String, _ number: String, _ commit: String) -> UpdateChecker.Build { .init(version: version, number: number, commit: commit) }
        let running = build("2.0.2", "900", "aaa")
        XCTAssertNil(UpdateChecker.installedWords(running: running, disk: running))
        XCTAssertEqual(UpdateChecker.installedWords(running: running, disk: build("2.0.3", "910", "bbb")), "2.0.3")
        XCTAssertEqual(UpdateChecker.installedWords(running: running, disk: build("2.0.2", "901", "bbb")), "A new build of 2.0.2")
        XCTAssertNil(UpdateChecker.installedWords(running: running, disk: build("2.0.2", "890", "bbb")), "an older build is no update")
        XCTAssertNil(UpdateChecker.installedWords(running: running, disk: build("2.0.1", "950", "bbb")))
        XCTAssertNil(UpdateChecker.Build(plist: [:]))
    }
}
