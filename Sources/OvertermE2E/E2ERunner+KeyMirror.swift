#if E2E
import AppKit

extension E2ERunner {
    /// TERM-N8: Mirror Keys over an island — every key typed in one tab's
    /// pane reaches the other's shell, the mirrored panes framed, a tab
    /// whose agent asks left out by name, and Stop takes it all away.
    /// Typed through the pane's own key path (`typeAsKeys`), never
    /// synthetic input.
    func keyMirrorChecks(group: TabGroup, first: Tab, second: Tab) async {
        app.beginKeyMirror(.group(group.id))
        check("Mirror Keys is on", app.keyMirror.isOn)
        check(
            "it names where keys go", app.keyMirror.summary == "Mirroring keys to 2 panes of \(group.name)", app.keyMirror.summary)
        check("its bar shows", app.groupBars?.isHidden == false)
        check(
            "both panes are framed",
            await eventually(2) {
                self.app.host(of: first)?.layoutSubtreeIfNeeded()
                return first.terminal.isMirrored && second.terminal.isMirrored && self.app.host(of: first)?.mirrorFramedPanes == 1
            })

        let file = out("mirrored")
        try? FileManager.default.removeItem(at: file)
        let before = app.keyMirror.mirrored
        first.terminal.typeAsKeys("echo m >> \(file.path)\r")
        check("each key went to the other pane", app.keyMirror.mirrored > before, "\(app.keyMirror.mirrored - before)")
        check(
            "both shells ran what was typed in one",
            await eventually(8) {
                (try? String(contentsOf: file, encoding: .utf8))?.split(separator: "\n").count == 2
            }, (try? String(contentsOf: file, encoding: .utf8)) ?? "missing")

        // A tab whose agent asks is left out: a key would answer it.
        _ = second.activity.agentAsked("Do you want to run this command?", visible: false)
        let held = app.keyMirror.mirrored
        first.terminal.typeAsKeys("x")
        check(
            "a pane whose agent asks gets no key, said by name",
            app.keyMirror.mirrored == held && app.keyMirror.summary.hasSuffix("— not to “\(second.title)” (its agent asks)")
                && !second.terminal.isMirrored,
            app.keyMirror.summary)
        // The stray key at the prompt, rubbed out before anything else types there.
        first.terminal.pressControlC()
        _ = second.activity.agentAnswered()

        app.stopKeyMirror()
        check("Stop turns it off", !app.keyMirror.isOn && app.groupBars?.isHidden == true)
        check(
            "and the frames go",
            await eventually(2) {
                self.app.host(of: first)?.layoutSubtreeIfNeeded()
                return !first.terminal.isMirrored && self.app.host(of: first)?.mirrorFramedPanes == 0
            })
        check("nothing is mirrored after", first.terminal.onKeySent == nil && second.terminal.onKeySent == nil)
    }
}
#endif
