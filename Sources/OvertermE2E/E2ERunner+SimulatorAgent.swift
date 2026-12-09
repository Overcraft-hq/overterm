#if E2E
import AppKit

/// BROW-N1 in the real app: the agents' `sim_` tools through the bridge's
/// own dispatch from a pane, and the simulator's ✦ Ask Agent — over
/// `FakeSimulatorControl`, so no simctl runs and no device is booted, read
/// or touched. The column's own simulator is never activated here.
extension E2ERunner {
    private func simCall(_ name: String, _ arguments: [String: Any] = [:], pane: String?) async -> (text: String, isError: Bool, image: Bool) {
        let message: [String: Any] = ["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": name, "arguments": arguments]]
        let answer = await BrowserMCP.handle(message, browser: { nil }, pane: pane)
        let result = answer?["result"] as? [String: Any]
        let content = result?["content"] as? [[String: Any]] ?? []
        let text = content.compactMap { $0["text"] as? String }.joined(separator: "\n") + ((answer?["error"] as? [String: Any])?["message"] as? String ?? "")
        return (text, answer?["error"] != nil || result?["isError"] as? Bool == true, content.contains { $0["type"] as? String == "image" })
    }

    private func simListed() async -> [String] {
        let listed = await BrowserMCP.handle(["jsonrpc": "2.0", "id": 1, "method": "tools/list"], browser: { nil })
        return ((listed?["result"] as? [String: Any])?["tools"] as? [[String: Any]])?.compactMap { $0["name"] as? String } ?? []
    }

    package func simulatorAgentScenario() async {
        let phone = SimulatorDevice(udid: "0E2E0000-0000-4000-8000-000000000001", name: "iPhone E2E", runtime: "iOS 26.2", isBooted: true)
        let off = SimulatorDevice(udid: "0E2E0000-0000-4000-8000-000000000002", name: "iPad E2E", runtime: "iOS 18.6", isBooted: false)
        let fake = FakeSimulatorControl(devices: [phone, off])
        SimulatorMCP.control = fake
        defer {
            SimulatorMCP.control = LiveSimulatorControl()
            SimulatorMCP.sceneStandIn = nil
            SimulatorMCP.screensStandIn = nil
        }
        guard let tab = app.store.selected else { return check("a tab to ask from", false) }
        let pane = tab.terminal.processTag

        // The window's own simulator, not shown: reads and simctl's verbs, no taps.
        let names = await simListed()
        check("agents are offered the simulator's tools", (SimulatorMCP.reads + SimulatorMCP.verbs).allSatisfy(names.contains), "\(names)")
        check("…but not tap and type while no simulator takes input", !names.contains("sim_tap") && !names.contains("sim_type"))
        let devices = await simCall("sim_devices", pane: pane)
        check(
            "sim_devices lists the Mac's simulators, the booted one marked",
            devices.text.contains("* \(phone.udid)  iPhone E2E — iOS 26.2  booted") && devices.text.contains("iPad E2E — iOS 18.6  shut down"),
            devices.text)
        let shot = await simCall("sim_screenshot", pane: pane)
        if let why = await Self.screenshotOCRFailure() {
            // CI's virtual Mac: the masking can't read, so no picture leaves.
            check(
                "where this Mac's OCR can't read, sim_screenshot gives no picture and says why",
                shot.isError && !shot.image && shot.text.contains("No screenshot left Overterm") && shot.text.contains(why), shot.text)
            unverifiedHere("sim_screenshot is a picture of the booted device", "this Mac's OCR can't read: \(why)")
        } else {
            check("sim_screenshot is a picture of the booted device", !shot.isError && shot.image && shot.text.contains("iPhone E2E"), shot.text)
        }
        let launch = await simCall("sim_launch", ["bundle_id": "com.example.shop"], pane: pane)
        check("sim_launch is simctl's line on the booted device", fake.ran.last == ["simctl", "launch", phone.udid, "com.example.shop"], "\(launch.text) \(fake.ran)")
        let file = await simCall("sim_open_url", ["url": "file:///etc/hosts"], pane: pane)
        check("a file: address is refused before simctl", file.isError && fake.ran.allSatisfy { !$0.contains("file:///etc/hosts") }, file.text)
        let down = await simCall("sim_appearance", ["appearance": "dark", "device": off.udid], pane: pane)
        check("a device that isn't booted is said so, never booted", down.isError && down.text.contains("isn't booted"), down.text)
        let tap = await simCall("sim_tap", ["x": 0.5, "y": 0.5], pane: pane)
        check("sim_tap is refused while the column's simulator isn't live", tap.isError && tap.text == SimulatorMCP.liveRefusal, tap.text)

        // A live pane (the fake's): tap and type listed, and sent there.
        let live = FakeSimulatorScreen(shownDevice: phone, takesInput: true)
        SimulatorMCP.screensStandIn = { [live] }
        SimulatorMCP.sceneStandIn = { _ in SimulatorAgentScene(screen: live) }
        let liveNames = await simListed()
        check("with a simulator taking input, sim_tap and sim_type are listed", liveNames.contains("sim_tap") && liveNames.contains("sim_type"), "\(liveNames)")
        _ = await simCall("sim_tap", ["x": 0.2, "y": 0.8], pane: pane)
        _ = await simCall("sim_type", ["text": "ok"], pane: pane)
        check("…and reach it", live.taps == [CGPoint(x: 0.2, y: 0.8)] && live.typed.count == 2, "\(live.taps) \(live.typed)")
        SimulatorMCP.sceneStandIn = nil
        SimulatorMCP.screensStandIn = nil

        Settings.shared.set("browser.simulatorAgentAccess", .bool(false))
        let offNames = await simListed()
        check("off in Settings, no sim_ tool is listed", !offNames.contains { $0.hasPrefix("sim_") }, "\(offNames)")
        Settings.shared.set("browser.simulatorAgentAccess", nil)

        // The toolbar's ✦, and what it hands an agent.
        guard let simulator = app.browserColumn?.simulator else { return check("the window has a simulator", false) }
        _ = simulator.view
        check("the simulator's toolbar has Ask Agent", simulator.askButton.identifier?.rawValue == "simulatorAskAgent" && simulator.onAskAgent != nil)
        check("…grey with no device's screen showing", !simulator.askButton.isEnabled)
        app.askAboutSimulator()
        check("Ask Agent opens the sheet", await eventually(10) { self.window.attachedSheet != nil })
        let prompt = await app.askAgentPrompt()
        check(
            "it names the device and its OS",
            prompt.contains("Simulator: iPhone E2E") && prompt.contains("OS: iOS 26.2") && prompt.contains("UDID: \(phone.udid)"), prompt)
        check("…with its screenshot kept, or why not", prompt.contains("Screenshot: ") || prompt.contains("No screenshot:"), prompt)
        if !prompt.contains("Screenshot: ") { note("this Mac's OCR couldn't read the picture: no screenshot left, as designed") }
        _ = clickSheetButton("Cancel")
        _ = await eventually(3) { self.window.attachedSheet == nil }
        check("no simctl ran but the fake's lines", fake.ran.allSatisfy { $0.first == "simctl" })
    }
}
#endif
