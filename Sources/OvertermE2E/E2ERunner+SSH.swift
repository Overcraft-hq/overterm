#if E2E
import AppKit
import Overterm
import OvertermShell

extension E2ERunner {
    /// Settings ▸ Terminal ▸ SSH: Ghostty's ssh-env and ssh-terminfo reach a
    /// new pane's config and its shell, and the shell integration's
    /// `"$GHOSTTY_BIN_DIR/ghostty" +ssh` runs in Overterm's bundle — against
    /// a stand-in `ssh` in the scenario's scratch folder that records what it
    /// is asked, never a host; the terminfo cache in the scratch folder too.
    func sshIntegrationChecks() async {
        let settings = Settings.shared
        settings.set(ShellIntegrationFeatures.sshEnvKey, .bool(true))
        settings.set(ShellIntegrationFeatures.sshTerminfoKey, .bool(true))
        let both: ShellIntegrationFeatures = [.sshEnv, .sshTerminfo]
        check(
            "the ssh settings reach Ghostty's config",
            await eventually(5) { GhosttyRuntime.shared.shellIntegrationFeatures(base: false)?.isSuperset(of: both) == true },
            "\(GhosttyRuntime.shared.shellIntegrationFeatures(base: false)?.rawValue ?? 0)")
        check(
            "and keep the user's other features",
            GhosttyRuntime.shared.shellIntegrationFeatures(base: false)?.subtracting(both)
                == GhosttyRuntime.shared.shellIntegrationFeatures(base: true)?.subtracting(both))

        let root = out("ssh")
        let bin = root.appendingPathComponent("bin")
        try? FileManager.default.createDirectory(at: bin, withIntermediateDirectories: true)
        let fake = bin.appendingPathComponent("ssh")
        let script = """
            #!/bin/sh
            d="\(root.path)"
            case " $* " in
              *" -G "*) printf 'user tester\\nhostname example.invalid\\nport 2222\\n'; exit 0 ;;
              *ControlMaster=yes*) cat > "$d/terminfo"; exit 0 ;;
            esac
            echo "$TERM" > "$d/session-term"
            """
        try? script.write(to: fake, atomically: true, encoding: .utf8)
        try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: fake.path)

        app.newTab(nil)
        await settledPrompt()
        let features = root.appendingPathComponent("features")
        await runAndExpect(
            "[[ $GHOSTTY_SHELL_FEATURES == *ssh-env*ssh-terminfo* ]] && echo yes > \(features.path)", file: features, content: "yes",
            "a new pane's shell gets both ssh features")
        let kind = root.appendingPathComponent("kind")
        await runAndExpect(
            "type ssh | grep -c function > \(kind.path)", file: kind, content: "1", "the shell integration wraps ssh")

        let state = root.appendingPathComponent("state")
        let term = root.appendingPathComponent("session-term")
        await runAndExpect(
            "(export XDG_STATE_HOME=\(state.path) PATH=\(bin.path):$PATH; ssh -p 2222 tester@example.invalid true)", file: term,
            content: "xterm-ghostty", "ssh runs through Overterm's ghostty +ssh: terminfo installed, TERM kept")
        let terminfo = (try? String(contentsOf: root.appendingPathComponent("terminfo"), encoding: .utf8)) ?? ""
        check("the stand-in host was sent xterm-ghostty's terminfo", terminfo.contains("xterm-ghostty"), String(terminfo.prefix(80)))
        let listed = root.appendingPathComponent("listed")
        await runAndExpect(
            "XDG_STATE_HOME=\(state.path) \"$GHOSTTY_BIN_DIR/ghostty\" +ssh-cache | grep -c example.invalid > \(listed.path)",
            file: listed, content: "1", "+ssh-cache lists the host")
        let refused = root.appendingPathComponent("refused")
        await runAndExpect(
            "\"$GHOSTTY_BIN_DIR/ghostty\" 2>/dev/null; echo $? > \(refused.path)", file: refused, content: "64",
            "a bare ghostty in a pane starts no second app")

        settings.set(ShellIntegrationFeatures.sshEnvKey, nil)
        settings.set(ShellIntegrationFeatures.sshTerminfoKey, nil)
    }
}
#endif
