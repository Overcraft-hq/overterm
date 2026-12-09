#if E2E
import AppKit

/// The `overterm` command (MCP-U5), in the real app: on a pane's PATH from
/// the bundle's Contents/Helpers and nowhere else — not in the app's own
/// environment, not in what a process the app starts outside a pane gets —
/// and, typed into a plain shell tab, `overterm tools` lists the pane's
/// tools with their hints, a read-only call prints the tool's answer, a
/// wrong call exits 2, and each call is the pane's own: logged for its tab
/// as the command's.
extension E2ERunner {
    package func overtermCLIScenario() async {
        guard let folder = OvertermCLIPath.folder else { return check("the bundle has Contents/Helpers/overterm", false, Bundle.main.bundlePath) }
        let appPath = ProcessInfo.processInfo.environment["PATH"] ?? ""
        check("the app's own PATH doesn't have it", !appPath.split(separator: ":").contains { String($0) == folder }, appPath)
        // What a process the app starts outside a pane finds: nothing.
        let outside = Process()
        outside.executableURL = URL(fileURLWithPath: "/bin/sh")
        outside.arguments = ["-c", "command -v overterm"]
        outside.standardOutput = FileHandle.nullDevice
        outside.standardError = FileHandle.nullDevice
        try? outside.run()
        outside.waitUntilExit()
        check("a process outside a pane finds no overterm", outside.terminationStatus != 0)

        check("the bridge serves", await eventually(10) { BrowserBridge.shared.isServing })
        app.newTab(in: scratch)
        guard let tab = app.store.selected, let shell = app.store.selected?.terminal else { return check("a shell tab", false) }
        check("its shell is up", await eventually(15) { shell.shellReported })
        let place = out("cli-where")
        let tools = out("cli-tools")
        let call = out("cli-call")
        let wrong = out("cli-wrong")
        let codes = out("cli-codes")
        // One line: each output to its file, the exit codes last — a file the scenario waits for.
        shell.insertText(
            "command -v overterm > \(place.path); overterm tools > \(tools.path) 2>&1; a=$?; "
                + "overterm call port_list scope=mine > \(call.path) 2>&1; b=$?; "
                + "overterm call no_such_tool --json '{}' > \(wrong.path) 2>&1; c=$?; echo \"$a $b $c\" > \(codes.path)")
        shell.pressReturn()
        check("the commands ran", await eventually(30) { ((try? String(contentsOf: codes, encoding: .utf8)) ?? "").contains(" ") })
        func read(_ url: URL) -> String { (try? String(contentsOf: url, encoding: .utf8)) ?? "" }
        let found = read(place).trimmingCharacters(in: .whitespacesAndNewlines)
        check("a pane finds overterm in the bundle", found == folder + "/overterm", found)
        let exits = read(codes).trimmingCharacters(in: .whitespacesAndNewlines)
        check("tools 0, a read-only call 0, a wrong call 2", exits == "0 0 2", exits)
        let listed = read(tools)
        check("overterm tools lists the pane's tools with their hints", listed.contains("port_list") && listed.contains("[read-only"), String(listed.prefix(300)))
        let answer = read(call)
        let object = (try? JSONSerialization.jsonObject(with: Data(answer.utf8))) as? [String: Any]
        check("overterm call port_list prints the tool's answer", object?["ports"] != nil, String(answer.prefix(200)))
        check("a wrong call says the bridge's sentence", read(wrong).contains("Unknown tool"), read(wrong))
        let token = BrowserBridge.shared.token(forPane: shell.processTag)
        check("the token is in no output", ![listed, answer, read(wrong)].contains { $0.contains(token) })
        let logged = MCPCallLog.shared.calls(of: tab.terminals.map(\.processTag))
        check("the call is the pane's, logged as the command's", logged.contains { $0.tool == "port_list" && $0.viaCLI }, "\(logged.count) calls")
    }
}
#endif
