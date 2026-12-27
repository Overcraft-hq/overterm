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

final class ScrollbackTests: XCTestCase {
    func testTrimsBlankRowsAndKeepsTheLastLines() {
        XCTAssertEqual(Scrollback.trimmed("a\nb\n   \n\n"), "a\nb")
        let many = (1...(Scrollback.maxLines + 50)).map(String.init).joined(separator: "\n")
        let kept = Scrollback.trimmed(many).components(separatedBy: "\n")
        XCTAssertEqual(kept.count, Scrollback.maxLines)
        XCTAssertEqual(kept.first, "51")
    }

    func testNothingWorthKeepingIsNotSaved() {
        XCTAssertNil(Scrollback.save("  \n\n  "))
    }

    func testTheLauncherPrintsOnceThenBecomesTheShell() {
        let script = Scrollback.launcherScript(shell: "/bin/zsh")
        XCTAssertTrue(script.hasPrefix("#!/bin/bash\n"))
        XCTAssertTrue(script.contains(#"cat "$OVERTERM_RESTORE""#))
        XCTAssertTrue(script.contains(#"rm -f "$OVERTERM_RESTORE""#), "printed once: a later shell in the pane doesn't repeat it")
        XCTAssertTrue(script.contains(#"exec -a "-zsh" "/bin/zsh" "$@""#), "a login shell, arguments passed on")
    }

    func testEachShellGetsALauncherThatKeepsWhatGhosttyGivesIt() throws {
        XCTAssertEqual(Scrollback.launcherName(for: "/bin/zsh"), "zsh")
        XCTAssertEqual(Scrollback.launcherName(for: "/opt/homebrew/bin/fish"), "fish")
        XCTAssertEqual(Scrollback.launcherName(for: "/opt/homebrew/bin/bash"), "bash", "Ghostty's bash integration: --posix and ENV, passed on")
        XCTAssertEqual(Scrollback.launcherName(for: "/bin/bash"), "restore-bash", "Apple's bash has no integration: a name Ghostty knows nothing by")
        XCTAssertEqual(Scrollback.launcherName(for: "/bin/tcsh"), "restore-tcsh")
        XCTAssertNil(Scrollback.launcherName(for: "/opt/homebrew/bin/nu"), "integrated by a name a launcher can't stand in for")
        XCTAssertNil(Scrollback.launcherName(for: "/usr/local/bin/elvish"))
        let bash = try XCTUnwrap(Scrollback.launcher(for: "/bin/bash"))
        XCTAssertTrue(try String(contentsOfFile: bash, encoding: .utf8).contains(#"exec -a "-bash" "/bin/bash" "$@""#))
        let zsh = try XCTUnwrap(Scrollback.launcher(for: "/bin/zsh"))
        XCTAssertEqual((zsh as NSString).lastPathComponent, "zsh", "Ghostty picks its integration by this name")
        XCTAssertFalse(zsh.contains(" "), "run through bash -c unquoted")
        XCTAssertTrue(FileManager.default.isExecutableFile(atPath: zsh))
    }

    /// Where a login zsh looks for its startup files: an empty folder, not
    /// the person's home, whose `.zprofile` would run.
    private func noStartupFiles() throws -> String {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-zdotdir-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: folder) }
        return folder.path
    }

    func testTheLauncherReallyPrintsAndDeletes() throws {
        let launcher = try XCTUnwrap(Scrollback.launcher(for: "/bin/zsh"))
        let saved = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-sb-\(UUID().uuidString).txt")
        try "old output line\n".write(to: saved, atomically: true, encoding: .utf8)
        let process = Process()
        process.executableURL = URL(fileURLWithPath: launcher)
        process.arguments = ["-c", "echo shell-ran"]
        process.environment = ["OVERTERM_RESTORE": saved.path, "PATH": "/usr/bin:/bin", "ZDOTDIR": try noStartupFiles()]
        let out = Pipe()
        process.standardOutput = out
        try process.run()
        process.waitUntilExit()
        let text = String(decoding: out.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
        XCTAssertTrue(text.hasPrefix("\u{1b}[H\u{1b}[2J\u{1b}[3Jold output line\n"), "login's greeting cleared, then the old text: \(text)")
        XCTAssertTrue(text.contains("restored from the last session"))
        XCTAssertTrue(text.hasSuffix("shell-ran\n"), "then the real shell, with the arguments")
        XCTAssertFalse(FileManager.default.fileExists(atPath: saved.path))
    }

    func testAReopenedTabsLineSaysItsProcessesDidntComeBack() throws {
        let launcher = try XCTUnwrap(Scrollback.launcher(for: "/bin/zsh"))
        let saved = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-sb-\(UUID().uuidString).txt")
        try "closed tab line\n".write(to: saved, atomically: true, encoding: .utf8)
        let process = Process()
        process.executableURL = URL(fileURLWithPath: launcher)
        process.arguments = ["-c", "echo \"[$OVERTERM_RESTORE_NOTE]\""]
        process.environment = [
            "OVERTERM_RESTORE": saved.path, "OVERTERM_RESTORE_NOTE": Scrollback.reopenedNote, "PATH": "/usr/bin:/bin", "ZDOTDIR": try noStartupFiles(),
        ]
        let out = Pipe()
        process.standardOutput = out
        try process.run()
        process.waitUntilExit()
        let text = String(decoding: out.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
        XCTAssertTrue(text.contains("closed tab line\n"))
        XCTAssertTrue(text.contains(Scrollback.reopenedNote))
        XCTAssertFalse(text.contains("restored from the last session"))
        XCTAssertTrue(text.hasSuffix("[]\n"), "the note isn't left in the shell's environment: \(text)")
    }

    func testABashLauncherPassesGhosttysPosixStartOn() throws {
        // As Ghostty starts a bash it integrates: `<launcher> --posix`, ENV
        // naming its script. The launcher's own bash reads no ENV; the
        // real one gets both.
        let launcher = try XCTUnwrap(Scrollback.launcher(for: "/opt/homebrew/bin/bash"))
        let script = try String(contentsOfFile: launcher, encoding: .utf8)
        XCTAssertTrue(script.contains(#"exec -a "-bash" "/opt/homebrew/bin/bash" "$@""#))
        let fake = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-fake-bash-\(UUID().uuidString)")
        try "#!/bin/sh\necho \"args=$* env=$ENV\"\n".write(to: fake, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: fake.path)
        defer { try? FileManager.default.removeItem(at: fake) }
        let ran = Scrollback.launcherScript(shell: fake.path)
        let runner = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-launch-\(UUID().uuidString)")
        try ran.write(to: runner, atomically: true, encoding: .utf8)
        defer { try? FileManager.default.removeItem(at: runner) }
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/bash")
        process.arguments = [runner.path, "--posix"]
        process.environment = ["ENV": "/x/ghostty.bash", "PATH": "/usr/bin:/bin"]
        let out = Pipe()
        process.standardOutput = out
        try process.run()
        process.waitUntilExit()
        let text = String(decoding: out.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
        XCTAssertEqual(text, "args=--posix env=/x/ghostty.bash\n")
    }

    func testColouredTextKeepsItsStylesAndLosesItsBlankRows() {
        let vt = "\u{1b}[31mred\u{1b}[0m line   \n\u{1b}[1mbold\u{1b}[0m\n\u{1b}[0m   \n\u{1b}[0m\n"
        XCTAssertEqual(Scrollback.trimmed(vt), "\u{1b}[31mred\u{1b}[0m line\n\u{1b}[1mbold\u{1b}[0m")
        XCTAssertTrue(Scrollback.isBlank("\u{1b}[0m \u{1b}[38;5;12m  "))
        XCTAssertFalse(Scrollback.isBlank("\u{1b}[0mx"))
        XCTAssertNil(Scrollback.save("\u{1b}[0m\n\u{1b}[0m  \n"), "styles alone are nothing worth keeping")
    }

    func testASavedCopyIsWrittenOverInPlace() throws {
        let name = try XCTUnwrap(Scrollback.save("first"))
        defer { Scrollback.remove(named: name) }
        XCTAssertEqual(Scrollback.save("second", as: name), name)
        let url = try XCTUnwrap(Scrollback.file(named: name))
        XCTAssertEqual(try String(contentsOf: url, encoding: .utf8), "second\n")
        let other = try XCTUnwrap(Scrollback.save("x", as: "../escape.txt"))
        XCTAssertFalse(other.contains("/"), "never a path: a new name instead")
        Scrollback.remove(named: other)
        Scrollback.remove(named: name)
        XCTAssertNil(Scrollback.file(named: name))
    }

    func testTheCrashNoteSaysWhen() {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        let locale = Locale(identifier: "en_US_POSIX")
        let saved = Date(timeIntervalSince1970: 1_700_000_000)  // 22:13 UTC
        let today = Scrollback.crashNote(savedAt: saved, now: saved.addingTimeInterval(600), calendar: calendar, locale: locale)
        XCTAssertTrue(today.hasPrefix("restored from 10:13"), today)
        XCTAssertTrue(today.contains(": Overterm didn't quit cleanly"), today)
        XCTAssertFalse(today.contains("2023"), "today: the time alone")
        let later = Scrollback.crashNote(savedAt: saved, now: saved.addingTimeInterval(86_400 * 2), calendar: calendar, locale: locale)
        XCTAssertTrue(later.contains("Nov 14, 2023"), later)
    }
}

final class ScrollbackSnapshotsTests: XCTestCase {
    final class Pane {}

    func testARoundReadsAFewThePanesReadLongestAgoFirst() {
        var snapshots = ScrollbackSnapshots()
        let panes = (0..<6).map { _ in Pane() }
        let first = snapshots.due(panes, limit: 4)
        XCTAssertTrue(first.elementsEqual(panes.prefix(4), by: ===))
        for (i, pane) in first.enumerated() {
            snapshots.record(ObjectIdentifier(pane), text: "t\(i)", at: Date(timeIntervalSince1970: 100)) { _, _ in "f\(i)" }
        }
        let second = snapshots.due(panes, limit: 4)
        XCTAssertTrue(second.prefix(2).elementsEqual(panes.suffix(2), by: ===), "never read first")
        XCTAssertEqual(second.count, 4)
    }

    func testUnchangedTextIsNotWrittenAgain() {
        var snapshots = ScrollbackSnapshots()
        let pane = ObjectIdentifier(Pane())
        var writes: [String?] = []
        let write: (String, String?) -> String? = { _, file in
            writes.append(file)
            return file ?? "copy.txt"
        }
        XCTAssertTrue(snapshots.record(pane, text: "a", at: Date(timeIntervalSince1970: 1), write: write))
        XCTAssertFalse(snapshots.record(pane, text: "a", at: Date(timeIntervalSince1970: 2), write: write))
        XCTAssertEqual(snapshots.entries[pane]?.readAt, Date(timeIntervalSince1970: 2), "still read: known current")
        XCTAssertTrue(snapshots.record(pane, text: "b", at: Date(timeIntervalSince1970: 3), write: write))
        XCTAssertEqual(writes, [nil, "copy.txt"], "the same file written over")
        XCTAssertEqual(snapshots.files[pane], "copy.txt")
    }

    func testAPaneNoLongerKeptLosesItsCopy() {
        var snapshots = ScrollbackSnapshots()
        let kept = Pane()
        let gone = Pane()
        snapshots.record(ObjectIdentifier(kept), text: "k", at: Date(timeIntervalSince1970: 50)) { _, _ in "k.txt" }
        snapshots.record(ObjectIdentifier(gone), text: "g", at: Date(timeIntervalSince1970: 10)) { _, _ in "g.txt" }
        XCTAssertEqual(snapshots.savedAt, Date(timeIntervalSince1970: 10), "the oldest copy")
        XCTAssertEqual(snapshots.keep(only: [ObjectIdentifier(kept)]), ["g.txt"])
        XCTAssertEqual(Set(snapshots.files.values), ["k.txt"])
        XCTAssertEqual(snapshots.savedAt, Date(timeIntervalSince1970: 50))
    }

    func testNothingWorthKeepingLeavesNoCopy() {
        var snapshots = ScrollbackSnapshots()
        let pane = ObjectIdentifier(Pane())
        snapshots.record(pane, text: "   ", at: Date()) { _, _ in nil }
        XCTAssertNil(snapshots.files[pane])
        XCTAssertNil(snapshots.savedAt)
    }
}
