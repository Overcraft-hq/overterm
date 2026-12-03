import Foundation

/// A shell pane's text comes back on the next launch: saved at quit (the
/// last lines, with their colours — Ghostty's own VT dump), printed into the
/// new pane before its shell starts. Between quits the session's autosave
/// keeps a copy of each changed pane (`ScrollbackSnapshots`), so a crash
/// brings back the last copy, its time said under it.
///
/// libghostty has no way to feed output into a surface, so a restored pane
/// runs a launcher instead of the shell: a script named after the shell
/// (Ghostty picks its shell integration by that name) that prints the saved
/// text, deletes it, and execs the real shell as a login shell. The
/// integration's environment (ZDOTDIR for zsh, XDG_DATA_DIRS for fish)
/// passes through, so cwd reporting and prompt marks keep working.
package enum Scrollback {
    /// How much of a pane comes back.
    package static let maxLines = 2000
    /// The environment variable naming the file a launcher prints.
    package static let fileVariable = "OVERTERM_RESTORE"
    /// The line printed under the text, when it isn't the last session's
    /// (a reopened tab's says its processes didn't come back).
    package static let noteVariable = "OVERTERM_RESTORE_NOTE"
    /// A reopened tab's line (TERM-G4).
    package static let reopenedNote = "reopened: the text only, nothing that ran in it came back"

    package static var directory: URL { AppEnvironment.supportDirectory.appendingPathComponent("scrollback", isDirectory: true) }

    /// Trailing blank rows dropped, the last `lines` kept (Settings ▸
    /// General decides how many; `maxLines` is its default). A row holding
    /// only escape sequences (a VT dump's style resets) is blank too, and a
    /// row's unstyled trailing spaces go: a narrower pane would wrap them.
    package static func trimmed(_ text: String, keeping count: Int = maxLines) -> String {
        var lines = text.components(separatedBy: "\n").map { line -> String in
            let line = line.hasSuffix("\r") ? String(line.dropLast()) : line
            if isBlank(line) { return "" }
            var end = line.endIndex
            while end > line.startIndex, line[line.index(before: end)] == " " { end = line.index(before: end) }
            return String(line[..<end])
        }
        while lines.last == "" { lines.removeLast() }
        return lines.suffix(count).joined(separator: "\n")
    }

    /// Whether a row says nothing once its CSI sequences are taken out.
    package static func isBlank(_ line: String) -> Bool {
        var visible = false
        var escape = false
        var csi = false
        for scalar in line.unicodeScalars {
            if csi {
                // A CSI sequence ends at its final byte, @ through ~.
                if (0x40...0x7E).contains(scalar.value) { csi = false }
            } else if escape {
                escape = false
                csi = scalar == "["
            } else if scalar == "\u{1b}" {
                escape = true
            } else if scalar != " " && scalar != "\r" && scalar != "\t" {
                visible = true
                break
            }
        }
        return !visible
    }

    /// The line under a pane's text when the session it comes from wasn't
    /// ended by a quit — the copy the autosave took (`savedAt`), and what
    /// that means. The time alone today, the date too on another day.
    package static func crashNote(savedAt: Date, now: Date = Date(), calendar: Calendar = .current, locale: Locale = .current) -> String {
        let formatter = DateFormatter()
        formatter.calendar = calendar
        formatter.timeZone = calendar.timeZone
        formatter.locale = locale
        formatter.dateStyle = calendar.isDate(savedAt, inSameDayAs: now) ? .none : .medium
        formatter.timeStyle = .short
        return "restored from \(formatter.string(from: savedAt)): Overterm didn't quit cleanly, anything printed after that is lost"
    }

    /// Writes a pane's text; the file's name (for the session), or nil
    /// when there was nothing worth keeping. `name`: the file to write over
    /// (an autosave's copy of the same pane), a new one when nil.
    package static func save(_ text: String, keeping count: Int = maxLines, as name: String? = nil) -> String? {
        let text = trimmed(text, keeping: count)
        guard !isBlank(text.replacingOccurrences(of: "\n", with: "")) else { return nil }
        let name = name.flatMap { $0.contains("/") ? nil : $0 } ?? UUID().uuidString + ".txt"
        do {
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            // Atomic: a crash mid-write must leave the last copy, not half of one.
            try Data((text + "\n").utf8).write(to: directory.appendingPathComponent(name), options: .atomic)
            return name
        } catch {
            return nil
        }
    }

    /// Deletes one saved file (a pane's copy no session needs any more).
    package static func remove(named name: String) {
        guard !name.contains("/"), !name.isEmpty else { return }
        try? FileManager.default.removeItem(at: directory.appendingPathComponent(name))
    }

    /// A saved file, if it is still there.
    package static func file(named name: String?) -> URL? {
        guard let name, !name.contains("/") else { return nil }
        let url = directory.appendingPathComponent(name)
        return FileManager.default.fileExists(atPath: url.path) ? url : nil
    }

    /// Deletes saved files no session refers to (a launcher deletes what it
    /// printed; this catches the rest).
    package static func removeAll(except keep: Set<String>) {
        let files = (try? FileManager.default.contentsOfDirectory(atPath: directory.path)) ?? []
        for name in files where !keep.contains(name) {
            try? FileManager.default.removeItem(at: directory.appendingPathComponent(name))
        }
    }

    /// Shells whose Ghostty integration comes through the environment, so a
    /// launcher named after them keeps it. bash's comes through its
    /// arguments (`--posix`) and `ENV`, which the launcher passes on — except
    /// Apple's own /bin/bash, which Ghostty never integrates.
    package static let supportedShells: Set<String> = ["zsh", "fish", "bash"]
    /// Shells Ghostty integrates by a name the launcher can't stand in for
    /// (its arguments for elvish, its config for nushell): no launcher.
    package static let unsupportedShells: Set<String> = ["elvish", "nu"]

    /// The launcher's own name for `shell`: the shell's name where Ghostty
    /// picks its integration by it; else one Ghostty recognises nothing
    /// in, so it integrates nothing — as it does for that shell itself
    /// (Apple's /bin/bash, sh, tcsh, ksh…). Nil: no launcher.
    package static func launcherName(for shell: String) -> String? {
        let name = (shell as NSString).lastPathComponent
        guard !name.isEmpty, !name.contains(" "), !unsupportedShells.contains(name) else { return nil }
        // Apple's bash 3.2 ignores ENV: named "bash", Ghostty would start it
        // in POSIX mode with nothing to undo it, and no profile read.
        if name == "bash", shell == "/bin/bash" { return "restore-bash" }
        return supportedShells.contains(name) ? name : "restore-\(name)"
    }

    /// The user's login shell, as login(1) would start it.
    package static var loginShell: String {
        if let entry = getpwuid(getuid()), let shell = entry.pointee.pw_shell { return String(cString: shell) }
        return ProcessInfo.processInfo.environment["SHELL"] ?? "/bin/zsh"
    }

    /// The launcher for `shell`, written if needed — nil for a shell it
    /// can't stand in front of. Lives in the temporary directory: Ghostty
    /// runs the command through `bash -c`, and "Application Support" has a
    /// space in it.
    package static func launcher(for shell: String = loginShell) -> String? {
        guard let name = launcherName(for: shell) else { return nil }
        let folder = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("overterm-restore", isDirectory: true)
        let url = folder.appendingPathComponent(name)
        let script = launcherScript(shell: shell)
        if (try? String(contentsOf: url, encoding: .utf8)) != script {
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try? script.write(to: url, atomically: true, encoding: .utf8)
            try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: url.path)
        }
        return url.path.contains(" ") ? nil : url.path
    }

    package static func launcherScript(shell: String) -> String {
        let name = (shell as NSString).lastPathComponent
        return """
            #!/bin/bash
            # Overterm: print this pane's text from the last session, then start the shell.
            if [ -n "$\(fileVariable)" ] && [ -f "$\(fileVariable)" ]; then
              # login(1) has just printed today's "Last login": the old text starts at the top.
              printf '\\033[H\\033[2J\\033[3J'
              cat "$\(fileVariable)"
              rm -f "$\(fileVariable)"
              # The text's colours end with it.
              printf '\\033[0m'
              printf '\\033[2m── %s ──\\033[0m\\n' "${\(noteVariable):-restored from the last session}"
            fi
            unset \(fileVariable) \(noteVariable)
            exec -a "-\(name)" "\(shell)" "$@"

            """
    }
}
