import AppKit
import ImageIO

/// What the agents' simulator tools reach the device by — `simctl`
/// (`SimulatorControl`); the tests and the scenario hand in a fake that
/// runs nothing and touches no device.
@MainActor
package protocol SimulatorAgentControl: AnyObject {
    func devices() async -> [SimulatorDevice]
    func screenshotPNG(_ udid: String) async -> Data?
    /// What `simctl` said when it refused, else nil.
    func perform(_ verb: SimulatorControl.Verb, on udid: String) async -> String?
    func setAppearance(_ udid: String, dark: Bool) async -> String?
}

/// `simctl`, as the Device menu runs it.
@MainActor
package final class LiveSimulatorControl: SimulatorAgentControl {
    package init() {}
    package func devices() async -> [SimulatorDevice] { await SimulatorControl.devices() }
    package func screenshotPNG(_ udid: String) async -> Data? { await SimulatorControl.screenshotPNG(udid) }
    package func perform(_ verb: SimulatorControl.Verb, on udid: String) async -> String? { await SimulatorControl.perform(verb, on: udid) }
    package func setAppearance(_ udid: String, dark: Bool) async -> String? { await SimulatorControl.setAppearance(udid, dark: dark) }
}

/// A window's simulator pane, as the tools see it: the device it shows,
/// and whether taps and keys from here reach it (`takesInput`).
@MainActor
package protocol SimulatorAgentScreen: AnyObject {
    /// The device on screen in the column — nil while the column shows
    /// something else.
    var shownDevice: SimulatorDevice? { get }
    var takesInput: Bool { get }
    /// A tap at a ratio of the screen; false when it couldn't be sent.
    func agentTap(at point: CGPoint) -> Bool
    /// The keys typed, in order; false when they couldn't be sent.
    func agentType(_ strokes: [SimulatorAgentInput.Stroke]) async -> Bool
}

/// The calling pane's place: its window's simulator, its tab's secret
/// values (screenshots masked by them) and whether the tab is pinned to
/// production (a screenshot asked first, as `browser_screenshot` is).
@MainActor
package struct SimulatorAgentScene {
    package var screen: SimulatorAgentScreen?
    package var secretValues: [String]
    package var production: Bool

    package init(screen: SimulatorAgentScreen? = nil, secretValues: [String] = [], production: Bool = false) {
        self.screen = screen
        self.secretValues = secretValues
        self.production = production
    }
}

/// The iOS simulator's agent tools (BROW-N1), on the bridge beside the
/// browser's: behind `browser.simulatorAgentAccess`. Reads — the devices,
/// a screenshot masked as the browser's — and `simctl`'s own verbs on a
/// booted device; taps and keys only while the pane's window shows the
/// simulator live (`takesInput`). `sim_open_url`, `sim_terminate`,
/// `sim_tap` and `sim_type` are asked first (`AgentToolGate`, in
/// `BrowserMCP.callTool`), as the browser's page actions are, unless the
/// person allowed the tool for the pane's session or always; a
/// production-pinned tab's screenshot is asked every time. Agents never
/// boot, erase or install: a booted device or nothing.
@MainActor
package enum SimulatorMCP {
    package static let reads = ["sim_devices", "sim_screenshot"]
    package static let verbs = ["sim_open_url", "sim_launch", "sim_terminate", "sim_appearance"]
    package static let input = ["sim_tap", "sim_type"]

    package static func handles(_ name: String) -> Bool { reads.contains(name) || verbs.contains(name) || input.contains(name) }

    /// `simctl`, or a test's fake.
    package static var control: SimulatorAgentControl = LiveSimulatorControl()
    /// The calling pane's scene, set at install (`OvertermFeatures`); a
    /// test's stand-in first.
    package nonisolated(unsafe) static var sceneStorage: @MainActor (String?) -> SimulatorAgentScene = { _ in SimulatorAgentScene() }
    package static var sceneStandIn: ((String?) -> SimulatorAgentScene)?
    /// Every window's simulator pane: `sim_tap` and `sim_type` are listed
    /// while one takes input.
    package nonisolated(unsafe) static var screensStorage: @MainActor () -> [SimulatorAgentScreen] = { [] }
    package static var screensStandIn: (() -> [SimulatorAgentScreen])?
    /// How a production-pinned tab's screenshot is asked (`MCPApprovals`).
    package static var ask: @MainActor (WriteConfirmation) async throws -> String? = { try await MCPApprovals.shared.ask($0) }
    /// The masking (`ScreenshotOCR`); a test's stand-in where no OCR runs.
    package static var mask: @MainActor (Data, [String]?) async throws -> PictureScreenshot = { try await ScreenshotOCR.masked($0, values: $1) }

    static func scene(_ pane: String?) -> SimulatorAgentScene { sceneStandIn?(pane) ?? sceneStorage(pane) }
    static var screens: [SimulatorAgentScreen] { screensStandIn?() ?? screensStorage() }

    /// Whether some window's simulator takes taps from Overterm now.
    package static var inputLive: Bool { screens.contains { $0.takesInput && $0.shownDevice?.isBooted == true } }

    /// Sets the provider, after Activity's (`OvertermFeatures.install`).
    package nonisolated static func install(
        scene: @escaping @MainActor (String?) -> SimulatorAgentScene, screens: @escaping @MainActor () -> [SimulatorAgentScreen]
    ) {
        sceneStorage = scene
        screensStorage = screens
        BrowserMCP.featuresStorage.append(
            BrowserMCP.Provider(
                handles: { handles($0) }, enabled: { $0.simulatorAgentAccess },
                unavailable: "The iOS simulator isn't available to agents — Settings ▸ Browser ▸ Simulator.",
                tools: { tools }, instructions: { _ in instructions },
                listed: { _, _ in inputLive ? inputTools : [] },
                call: { name, arguments, context in try await call(name, arguments, pane: context.pane) },
                said: { AgentText.scrub($0.localizedDescription) }))
    }

    package static let instructions =
        "The iOS simulator beside your terminal in Overterm (the person sees it): sim_devices lists this Mac's simulators, sim_screenshot shows a booted one's screen (secrets boxed out), sim_open_url opens an address or a deep link on it, sim_launch and sim_terminate an app by its bundle identifier, sim_appearance switches light or dark. sim_open_url, sim_terminate, sim_tap and sim_type ask the person in Overterm first unless they allowed that tool for your session or always; a denied call says so — don't call it again for the same thing. sim_tap and sim_type are there only while the simulator shows in the column and takes taps from Overterm. Tools act on the device the column shows, else the first booted; give device (a UDID from sim_devices) for another. Nothing boots a simulator for you: ask the person to."

    private static let deviceProperty: [String: Any] = [
        "type": "string", "description": "A booted simulator's UDID from sim_devices. Optional: the one the column shows, else the first booted.",
    ]

    package static let tools: [[String: Any]] = [
        tool("sim_devices", "This Mac's iOS simulators: UDID, name, OS and whether booted; * marks the one the tools act on by default.", [:]),
        tool(
            "sim_screenshot",
            "A booted simulator's screen as a PNG at its own resolution. Text that looks secret (token shapes, the tab's secret env values) is boxed out, read by OCR — it may miss some; the reply says how many regions and the picture's size.",
            ["device": deviceProperty]),
        tool(
            "sim_open_url", "Open an address on a booted simulator: https://… in its Safari, or an app's own scheme (a deep link, myapp://orders/1). Never file:, javascript: or data:.",
            ["url": ["type": "string", "description": "The address, with its scheme; localhost:3000 opens as http."], "device": deviceProperty],
            required: ["url"]),
        tool(
            "sim_launch", "Launch an app installed on a booted simulator, by its bundle identifier.",
            ["bundle_id": ["type": "string", "description": "Reverse-DNS, like com.example.shop."], "device": deviceProperty], required: ["bundle_id"]),
        tool(
            "sim_terminate", "Terminate a running app on a booted simulator, by its bundle identifier.",
            ["bundle_id": ["type": "string", "description": "Reverse-DNS, like com.example.shop."], "device": deviceProperty], required: ["bundle_id"]),
        tool(
            "sim_appearance", "Switch a booted simulator to light or dark appearance.",
            ["appearance": ["type": "string", "enum": ["light", "dark"]] as [String: Any], "device": deviceProperty], required: ["appearance"]),
    ]

    /// Listed only while a window's simulator takes input.
    package static let inputTools: [[String: Any]] = [
        tool(
            "sim_tap",
            "Tap the simulator the column shows, at a place given as fractions of its screen from the top left (x 0…1 across, y 0…1 down: a screenshot's pixel divided by its width or height). Take sim_screenshot after to see what it did.",
            [
                "x": ["type": "number", "minimum": 0, "maximum": 1, "description": "Across, 0 the left edge, 1 the right."] as [String: Any],
                "y": ["type": "number", "minimum": 0, "maximum": 1, "description": "Down, 0 the top edge, 1 the bottom."] as [String: Any],
            ], required: ["x", "y"]),
        tool(
            "sim_type",
            "Type into the simulator the column shows, as its hardware keyboard (US layout): ASCII letters, digits, punctuation, spaces, tabs and newlines — tap a field first. At most 500 characters.",
            ["text": ["type": "string", "description": "What to type; \\n presses Return."]], required: ["text"]),
    ]

    private static func tool(_ name: String, _ description: String, _ properties: [String: Any], required: [String] = []) -> [String: Any] {
        ["name": name, "description": description, "inputSchema": ["type": "object", "properties": properties, "required": required] as [String: Any]]
    }

    // MARK: Calls

    package static func call(_ name: String, _ arguments: [String: Any], pane: String?) async throws -> [String: Any] {
        guard handles(name) else { throw BrowserMCP.ToolError(message: "Unknown tool: \(name).") }
        let scene = scene(pane)
        switch name {
        case "sim_devices":
            return BrowserMCP.textResult(await devicesText(scene: scene))
        case "sim_screenshot":
            return try await screenshot(arguments, scene: scene)
        case "sim_open_url":
            let url: String
            switch SimulatorAgentInput.url(arguments["url"] as? String ?? "") {
            case .open(let checked): url = checked
            case .refused(let why): throw BrowserMCP.ToolError(message: why)
            }
            let device = try await target(arguments, scene: scene)
            return try await perform(.openURL(url), on: device, done: "Opened \(url) on \(device.label).")
        case "sim_launch", "sim_terminate":
            guard let bundle = SimulatorAgentInput.bundleID(arguments["bundle_id"] as? String ?? "") else {
                throw BrowserMCP.ToolError(message: "\(name) needs “bundle_id”, a bundle identifier like com.example.shop.")
            }
            let device = try await target(arguments, scene: scene)
            return name == "sim_launch"
                ? try await perform(.launch(bundle), on: device, done: "Launched \(bundle) on \(device.label).")
                : try await perform(.terminate(bundle), on: device, done: "Terminated \(bundle) on \(device.label).")
        case "sim_appearance":
            guard let appearance = arguments["appearance"] as? String, ["light", "dark"].contains(appearance) else {
                throw BrowserMCP.ToolError(message: "sim_appearance needs “appearance”: light or dark.")
            }
            let device = try await target(arguments, scene: scene)
            if let refusal = await control.setAppearance(device.udid, dark: appearance == "dark") {
                throw BrowserMCP.ToolError.result(message: "simctl refused: \(firstLine(refusal))")
            }
            return BrowserMCP.textResult("\(device.label) is in \(appearance) appearance.")
        case "sim_tap":
            guard let x = SimulatorAgentInput.ratio(arguments["x"]), let y = SimulatorAgentInput.ratio(arguments["y"]) else {
                throw BrowserMCP.ToolError(message: "sim_tap needs “x” and “y”, each a fraction of the screen from 0 to 1.")
            }
            let (screen, device) = try live(scene)
            guard screen.agentTap(at: CGPoint(x: x, y: y)) else { throw BrowserMCP.ToolError.result(message: liveRefusal) }
            return BrowserMCP.textResult("Tapped \(device.label) at x \(rounded(x)), y \(rounded(y)). Take sim_screenshot to see what it did.")
        case "sim_type":
            let strokes: [SimulatorAgentInput.Stroke]
            switch SimulatorAgentInput.strokes(for: arguments["text"] as? String ?? "") {
            case .success(let made): strokes = made
            case .failure(let refusal): throw BrowserMCP.ToolError(message: refusal.message)
            }
            let (screen, device) = try live(scene)
            guard await screen.agentType(strokes) else { throw BrowserMCP.ToolError.result(message: liveRefusal) }
            return BrowserMCP.textResult("Typed \(strokes.count) characters into \(device.label).")
        default:
            throw BrowserMCP.ToolError(message: "Unknown tool: \(name).")
        }
    }

    package static let noneBooted =
        "No simulator is booted. Agents don't boot one: ask the person to pick a device in the simulator beside the terminal (the phone in the title bar)."
    package static let liveRefusal =
        "Taps and keys reach the simulator only while it shows beside your terminal and takes taps from Overterm (Xcode 27's simulators take them only in Simulator.app). sim_open_url and sim_launch still work."

    /// The device a call acts on: the one named (a UDID among those listed,
    /// booted), else the one the column shows, else the first booted.
    package static func target(_ arguments: [String: Any], scene: SimulatorAgentScene) async throws -> SimulatorDevice {
        let devices = await control.devices()
        if let given = arguments["device"] {
            guard let udid = given as? String, SimulatorAgentInput.isUDID(udid) else {
                throw BrowserMCP.ToolError(message: "“device” is a simulator's UDID, as sim_devices lists it.")
            }
            guard let device = devices.first(where: { $0.udid.caseInsensitiveCompare(udid) == .orderedSame }) else {
                throw BrowserMCP.ToolError.result(message: "No simulator \(udid) on this Mac: sim_devices lists them.")
            }
            guard device.isBooted else {
                throw BrowserMCP.ToolError.result(message: "\(device.label) isn't booted. Agents don't boot one: ask the person to pick it in the simulator beside the terminal.")
            }
            return device
        }
        if let device = defaultDevice(devices, scene: scene) { return device }
        throw BrowserMCP.ToolError.result(message: noneBooted)
    }

    /// The one the column shows when it is booted, else the first booted. Pure.
    package static func defaultDevice(_ devices: [SimulatorDevice], scene: SimulatorAgentScene) -> SimulatorDevice? {
        if let shown = scene.screen?.shownDevice, let device = devices.first(where: { $0.udid == shown.udid && $0.isBooted }) { return device }
        return devices.first(where: \.isBooted)
    }

    private static func live(_ scene: SimulatorAgentScene) throws -> (SimulatorAgentScreen, SimulatorDevice) {
        guard let screen = scene.screen, screen.takesInput, let device = screen.shownDevice, device.isBooted else {
            throw BrowserMCP.ToolError.result(message: liveRefusal)
        }
        return (screen, device)
    }

    private static func perform(_ verb: SimulatorControl.Verb, on device: SimulatorDevice, done: String) async throws -> [String: Any] {
        if let refusal = await control.perform(verb, on: device.udid) {
            throw BrowserMCP.ToolError.result(message: "\(verb.failure): \(firstLine(refusal))")
        }
        return BrowserMCP.textResult(done)
    }

    package static func devicesText(scene: SimulatorAgentScene) async -> String {
        let devices = await control.devices()
        guard !devices.isEmpty else { return "No simulators on this Mac (Xcode's simulator runtimes aren't installed, or simctl didn't answer)." }
        let chosen = defaultDevice(devices, scene: scene)
        var lines = devices.map { device in
            "\(device.udid == chosen?.udid ? "*" : " ") \(device.udid)  \(device.name) — \(device.runtime)  \(device.isBooted ? "booted" : "shut down")"
        }
        if chosen == nil { lines.append(noneBooted) }
        let live = scene.screen.map { $0.takesInput && $0.shownDevice?.isBooted == true } ?? false
        lines.append(
            live
                ? "The column shows \(scene.screen?.shownDevice?.label ?? "it") live: sim_tap and sim_type reach it."
                : "No simulator takes taps from Overterm in your window now: sim_tap and sim_type are off.")
        return lines.joined(separator: "\n")
    }

    private static func screenshot(_ arguments: [String: Any], scene: SimulatorAgentScene) async throws -> [String: Any] {
        let device = try await target(arguments, scene: scene)
        let masking = Settings.shared.browserAgentScreenshotMasking
        if scene.production {
            let question = WriteConfirmation(
                title: "Let the agent take a screenshot of the simulator?", scope: device.label, production: true,
                detail: "This tab is pinned to production. The picture goes into the agent's transcript"
                    + (masking ? ", with what looks secret boxed out — masking may miss some." : ", unmasked: browser.agentScreenshotMasking is off."),
                button: "Take Screenshot")
            guard try await ask(question) != nil else {
                throw BrowserMCP.ToolError.result(message: "The screenshot was declined in Overterm: this tab is pinned to production.")
            }
        }
        let shot = try await picture(of: device, values: masking ? scene.secretValues : nil)
        return [
            "content": [
                ["type": "image", "data": shot.png.base64EncodedString(), "mimeType": "image/png"],
                ["type": "text", "text": "\(device.label)\(size(shot.png).map { ", \($0)" } ?? ""). \(shot.caption)"],
            ]
        ]
    }

    /// The device's screen, masked by `values` (nil: as it is); a picture
    /// masking can't read never leaves.
    package static func picture(of device: SimulatorDevice, values: [String]?) async throws -> PictureScreenshot {
        guard let png = await control.screenshotPNG(device.udid) else {
            throw BrowserMCP.ToolError.result(message: "simctl took no screenshot of \(device.label).")
        }
        do {
            return try await mask(png, values)
        } catch {
            throw BrowserMCP.ToolError.result(message: "No screenshot left Overterm: its text couldn't be read to mask it (\(error.localizedDescription)).")
        }
    }

    /// "1206×2622 px", read off the PNG's header.
    package static func size(_ png: Data) -> String? {
        guard let source = CGImageSourceCreateWithData(png as CFData, nil),
            let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
            let width = properties[kCGImagePropertyPixelWidth] as? Int, let height = properties[kCGImagePropertyPixelHeight] as? Int
        else { return nil }
        return "\(width)×\(height) px"
    }

    private static func rounded(_ value: Double) -> String { String(format: "%.3f", value) }

    private static func firstLine(_ text: String) -> String {
        let line = text.split(whereSeparator: \.isNewline).first.map(String.init) ?? text
        return line.count > 300 ? String(line.prefix(299)) + "…" : line
    }

    // MARK: Ask Agent

    /// What the simulator's ✦ hands an agent (`askAboutSimulator`): the
    /// device, its OS, whether it takes taps, and its screenshot — masked
    /// as `sim_screenshot` masks — kept as a file. Nil with none booted.
    package static func brief(scene: SimulatorAgentScene, masking: Bool, folder: URL) async -> String? {
        let devices = await control.devices()
        guard let device = defaultDevice(devices, scene: scene) else { return nil }
        var lines = [
            "Simulator: \(device.name)", "OS: \(device.runtime)", "UDID: \(device.udid)",
            "Input: "
                + (scene.screen?.takesInput == true && scene.screen?.shownDevice?.udid == device.udid
                    ? "live — taps and keys from Overterm reach it (sim_tap, sim_type)" : "a picture here — sim_open_url and sim_launch still work"),
        ]
        do {
            let shot = try await picture(of: device, values: masking ? scene.secretValues : nil)
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let file = folder.appendingPathComponent("simulator-\(Int(Date().timeIntervalSince1970)).png")
            try shot.png.write(to: file)
            if shot.masked { lines.append("Screenshot masking: \(shot.caption).") }
            lines.append("Screenshot: \(file.path)")
        } catch let error as BrowserMCP.ToolError {
            lines.append("No screenshot: \(error.message)")
        } catch {
            lines.append("No screenshot: \(error.localizedDescription)")
        }
        return lines.joined(separator: "\n")
    }
}

extension SimulatorViewController: SimulatorAgentScreen {
    package var shownDevice: SimulatorDevice? { isActive ? selected : nil }

    package func agentTap(at point: CGPoint) -> Bool {
        guard takesInput, let input = mirrorInput else { return false }
        input.tap(at: point)
        return true
    }

    package func agentType(_ strokes: [SimulatorAgentInput.Stroke]) async -> Bool {
        guard takesInput else { return false }
        for stroke in strokes {
            // Read again each key: the column may have closed meanwhile.
            guard let input = mirrorInput else { return false }
            if stroke.shift { input.key(.down, code: SimulatorAgentInput.shiftCode) }
            input.key(.down, code: stroke.code)
            try? await Task.sleep(nanoseconds: 12_000_000)
            input.key(.up, code: stroke.code)
            if stroke.shift { input.key(.up, code: SimulatorAgentInput.shiftCode) }
            try? await Task.sleep(nanoseconds: 12_000_000)
        }
        return true
    }
}
