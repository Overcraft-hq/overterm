import AppKit

/// `simctl`, the way the rest of the app runs tools: a GCD thread per call
/// (`Git.run`), never the main one and never a blocked concurrency thread.
package enum SimulatorControl {
    private static let xcrun = URL(fileURLWithPath: "/usr/bin/xcrun")
    private static var scratch: URL { FileManager.default.temporaryDirectory }

    /// Whether there are command line tools with a simulator behind them —
    /// `xcrun` is on every Mac, Xcode is not.
    package static func isPresent() async -> Bool { await developerDirectory() != nil }

    /// `xcode-select -p`, asked once: Simulator.app lives under it.
    nonisolated(unsafe) private static var developerPath: String?
    private static let pathLock = NSLock()

    package static func developerDirectory() async -> String? {
        if let known = pathLock.withLock({ developerPath }) { return known }
        guard
            let path = try? await Git.run(
                URL(fileURLWithPath: "/usr/bin/xcode-select"), ["-p"], in: scratch, timeout: 10
            ).trimmingCharacters(in: .whitespacesAndNewlines), !path.isEmpty,
            FileManager.default.fileExists(atPath: path)
        else { return nil }
        pathLock.withLock { developerPath = path }
        return path
    }

    /// Every available device, booted first (SimulatorList's order).
    package static func devices() async -> [SimulatorDevice] {
        guard let json = try? await Git.run(xcrun, ["simctl", "list", "devices", "--json"], in: scratch, timeout: 30) else { return [] }
        return SimulatorList.devices(fromJSON: Data(json.utf8))
    }

    /// Boots a device (and leaves it booted); `simctl` says so itself when
    /// it is already up, which is not an error here. What `simctl` said
    /// when it couldn't, else nil (BROW-U10).
    @discardableResult
    package static func boot(_ udid: String) async -> String? {
        do {
            _ = try await Git.run(xcrun, ["simctl", "boot", udid], in: scratch, success: [0, 149, 164], timeout: 60)
            return nil
        } catch {
            return error.localizedDescription
        }
    }

    /// `simctl ui <device> appearance light|dark` — what Simulator.app's
    /// Features ▸ Toggle Appearance does, in every Xcode that has `ui`.
    /// Pure.
    package static func appearanceArguments(_ udid: String, dark: Bool) -> [String] {
        ["simctl", "ui", udid, "appearance", dark ? "dark" : "light"]
    }

    /// The device in light or dark appearance (BROW-U11); what `simctl`
    /// said when it refused, else nil.
    package static func setAppearance(_ udid: String, dark: Bool) async -> String? {
        do {
            _ = try await Git.run(xcrun, appearanceArguments(udid, dark: dark), in: scratch, timeout: 20)
            return nil
        } catch {
            return error.localizedDescription
        }
    }

    /// What the Device menu does to apps on a booted device (BROW-G11),
    /// each one `simctl` line — what works whether or not the device takes
    /// taps from this pane.
    package enum Verb: Equatable, Sendable {
        case openURL(String)
        case install(URL)
        case launch(String)
        case terminate(String)

        /// `simctl`'s arguments for it on `udid`. Pure.
        package func arguments(_ udid: String) -> [String] {
            switch self {
            case .openURL(let url): ["simctl", "openurl", udid, url]
            case .install(let app): ["simctl", "install", udid, app.path]
            case .launch(let bundle): ["simctl", "launch", udid, bundle]
            case .terminate(let bundle): ["simctl", "terminate", udid, bundle]
            }
        }

        /// What the note line says when `simctl` refused it.
        package var failure: String {
            switch self {
            case .openURL: "Couldn't open the address"
            case .install(let app): "Couldn't install \(app.lastPathComponent)"
            case .launch(let bundle): "Couldn't launch \(bundle)"
            case .terminate(let bundle): "Couldn't terminate \(bundle)"
            }
        }
    }

    /// A scenario's recorder in place of `simctl`: it hears the arguments
    /// and answers what `simctl` would have refused with, nil for done.
    /// No device is booted by a test.
    @MainActor package static var verbStandIn: (([String]) -> String?)?

    /// Runs `verb` on a booted device; what `simctl` said when it refused, else nil.
    @MainActor package static func perform(_ verb: Verb, on udid: String) async -> String? {
        let arguments = verb.arguments(udid)
        if let standIn = verbStandIn { return standIn(arguments) }
        do {
            _ = try await Git.run(xcrun, arguments, in: scratch, timeout: 120)
            return nil
        } catch {
            return error.localizedDescription
        }
    }

    /// A scenario's answers in place of `simctl ui <device> <option>`'s:
    /// it hears the arguments and says what `simctl` would have printed.
    @MainActor package static var readStandIn: (([String]) -> String?)?

    /// Changes `setting` on a device (BROW-N6): one `simctl` line, off the
    /// main thread, stopped at its timeout; what `simctl` said when it
    /// refused, else nil. A scenario's recorder hears the line instead,
    /// and an isolated run without one runs nothing: a test changes no device.
    @MainActor package static func apply(_ setting: SimulatorSetting, on udid: String) async -> String? {
        let arguments = setting.arguments(udid)
        if let standIn = verbStandIn { return standIn(arguments) }
        guard !AppEnvironment.isIsolated else { return "not run: a test changes no device" }
        do {
            _ = try await Git.run(xcrun, arguments, in: scratch, timeout: setting.timeout)
            return nil
        } catch {
            return error.localizedDescription
        }
    }

    /// What `simctl ui` prints for one option, nil when it couldn't say.
    /// An isolated run reads only a stand-in.
    @MainActor package static func read(_ reading: SimulatorSetting.Reading, on udid: String) async -> String? {
        let arguments = reading.arguments(udid)
        if let standIn = readStandIn { return standIn(arguments) }
        guard !AppEnvironment.isIsolated else { return nil }
        return try? await Git.run(xcrun, arguments, in: scratch, timeout: 10)
    }

    /// `simctl openurl <device> <url>`: a page's address in the device's
    /// Safari (View ▸ Develop ▸ Open in Simulator). Pure.
    package static func openURLArguments(_ udid: String, url: URL) -> [String] {
        ["simctl", "openurl", udid, url.absoluteString]
    }

    /// Opens `url` on the device ("booted": the one booted); what `simctl`
    /// said when it couldn't, else nil.
    package static func openURL(_ udid: String, url: URL) async -> String? {
        do {
            _ = try await Git.run(xcrun, openURLArguments(udid, url: url), in: scratch, timeout: 30)
            return nil
        } catch {
            return error.localizedDescription
        }
    }

    /// An app bundle's identifier, read from its Info.plist: what Launch
    /// and Terminate name after an install. Nil when it has none.
    package static func bundleIdentifier(of app: URL) -> String? {
        let plist = app.appendingPathComponent("Info.plist")
        guard let data = try? Data(contentsOf: plist),
            let info = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any],
            let identifier = info["CFBundleIdentifier"] as? String, !identifier.isEmpty
        else { return nil }
        return identifier
    }

    /// An address a person typed, as one `openurl` takes: a URL with a
    /// scheme as it is, a bare host (`localhost:3000`) as http. Nil for
    /// nothing or for what can't be one. Pure.
    package static func openableURL(_ typed: String) -> String? {
        let text = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, !text.contains(" ") else { return nil }
        if let url = URL(string: text), let scheme = url.scheme, !scheme.isEmpty, text.contains(":") {
            // `localhost:3000` reads as scheme "localhost": a host, not a scheme.
            if url.host == nil, let port = url.path.split(separator: "/").first, Int(port) != nil || text.hasPrefix("localhost:") {
                return URL(string: "http://" + text).map(\.absoluteString)
            }
            return url.absoluteString
        }
        return URL(string: "http://" + text).flatMap { $0.host == nil ? nil : $0.absoluteString }
    }

    /// Simulator.app — the window we mirror is its.
    package static func openSimulator(device: SimulatorDevice?, activate: Bool = false) async {
        guard let developer = await developerDirectory() else { return }
        if let device, !device.isBooted { await boot(device.udid) }
        let app = URL(fileURLWithPath: developer).appendingPathComponent("Applications/Simulator.app")
        guard FileManager.default.fileExists(atPath: app.path) else { return }
        let configuration = NSWorkspace.OpenConfiguration()
        // It comes up where it was; Overterm keeps the keyboard unless the
        // point was to go and tap on it.
        configuration.activates = activate
        _ = try? await NSWorkspace.shared.openApplication(at: app, configuration: configuration)
    }

    /// The device's own screen, straight out of CoreSimulator — no window
    /// and no screen recording. A BMP: `simctl` spends most of a PNG's
    /// 0.6 s encoding it, and this pane throws the pixels away anyway
    /// (SimulatorMirror cuts the frame down with ImageIO).
    package static func screenshot(_ udid: String) async -> Data? {
        let file = scratch.appendingPathComponent("overterm-sim-\(udid).bmp")
        guard (try? await Git.run(xcrun, ["simctl", "io", udid, "screenshot", "--type", "bmp", file.path], in: scratch, timeout: 20)) != nil
        else { return nil }
        defer { try? FileManager.default.removeItem(at: file) }
        return try? Data(contentsOf: file)
    }

    /// The device's screen as a PNG, at its own resolution: the camera
    /// button's picture (`SimulatorViewController.takeScreenshot`).
    package static func screenshotPNG(_ udid: String) async -> Data? {
        let file = scratch.appendingPathComponent("overterm-sim-\(udid)-\(UUID().uuidString).png")
        guard (try? await Git.run(xcrun, ["simctl", "io", udid, "screenshot", "--type", "png", file.path], in: scratch, timeout: 20)) != nil
        else { return nil }
        defer { try? FileManager.default.removeItem(at: file) }
        return try? Data(contentsOf: file)
    }
}
