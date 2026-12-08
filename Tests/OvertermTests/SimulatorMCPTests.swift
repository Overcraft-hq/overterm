import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermSimulator
@testable import OvertermShell

/// BROW-N1: the agents' simulator tools over a fake `simctl` and a fake
/// pane — no device is booted, read or touched, and no simctl runs.
@MainActor
final class SimulatorMCPTests: XCTestCase {
    private let booted = SimulatorDevice(udid: "11111111-2222-3333-4444-555555555555", name: "iPhone 17 Pro", runtime: "iOS 26.2", isBooted: true)
    private let other = SimulatorDevice(udid: "AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE", name: "iPad Air", runtime: "iOS 26.2", isBooted: true)
    private let shut = SimulatorDevice(udid: "99999999-8888-7777-6666-555555555555", name: "iPhone 16e", runtime: "iOS 18.6", isBooted: false)
    private var fake: FakeSimulatorControl!
    private var screen: FakeSimulatorScreen!
    private var masked: [[String]?] = []
    private var production = false

    override func setUp() async throws {
        _ = BrowserMCP.features
        fake = FakeSimulatorControl(devices: [booted, other, shut])
        screen = FakeSimulatorScreen(shownDevice: other, takesInput: false)
        SimulatorMCP.control = fake
        SimulatorMCP.sceneStandIn = { [unowned self] _ in
            SimulatorAgentScene(screen: self.screen, secretValues: ["s3cr3t-value"], production: self.production)
        }
        SimulatorMCP.screensStandIn = { [unowned self] in [self.screen] }
        SimulatorMCP.mask = { [unowned self] png, values in
            self.masked.append(values)
            return PictureScreenshot(png: png, hidden: 0, masked: values != nil)
        }
    }

    override func tearDown() async throws {
        SimulatorMCP.control = LiveSimulatorControl()
        SimulatorMCP.sceneStandIn = nil
        SimulatorMCP.screensStandIn = nil
        SimulatorMCP.mask = { try await ScreenshotOCR.masked($0, values: $1) }
        SimulatorMCP.ask = { try await MCPApprovals.shared.ask($0) }
        Settings.shared.set("browser.simulatorAgentAccess", nil)
        Settings.shared.set("browser.agentScreenshotMasking", nil)
    }

    private func call(_ name: String, _ arguments: [String: Any] = [:]) async -> [String: Any] {
        let answer = await BrowserMCP.handle(
            ["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": name, "arguments": arguments]], browser: { nil })
        return answer ?? [:]
    }

    private func text(_ answer: [String: Any]) -> String {
        let content = (answer["result"] as? [String: Any])?["content"] as? [[String: Any]] ?? []
        return content.compactMap { $0["text"] as? String }.joined(separator: "\n")
    }

    private func isError(_ answer: [String: Any]) -> Bool { (answer["result"] as? [String: Any])?["isError"] as? Bool == true }
    private func isProtocolError(_ answer: [String: Any]) -> Bool { answer["error"] != nil }

    private func listed() async -> [String] {
        let answer = await BrowserMCP.handle(["jsonrpc": "2.0", "id": 1, "method": "tools/list"], browser: { nil })
        return ((answer?["result"] as? [String: Any])?["tools"] as? [[String: Any]] ?? []).compactMap { $0["name"] as? String }
    }

    func testTheSettingIsOnByDefaultAndHeld() {
        let spec = SettingsSchema.byKey["browser.simulatorAgentAccess"]
        XCTAssertEqual(spec?.defaultValue, .bool(true))
        XCTAssertEqual(spec?.requires, "browser.simulator")
        XCTAssertTrue(spec?.heldWhenEditedOutside == true)
    }

    func testTapAndTypeAreListedOnlyWhileTheSimulatorTakesInput() async {
        var names = await listed()
        XCTAssertTrue(Set(SimulatorMCP.reads + SimulatorMCP.verbs).isSubset(of: names), "\(names)")
        XCTAssertFalse(names.contains("sim_tap") || names.contains("sim_type"))
        screen.takesInput = true
        names = await listed()
        XCTAssertTrue(names.contains("sim_tap") && names.contains("sim_type"))
        Settings.shared.set("browser.simulatorAgentAccess", .bool(false))
        names = await listed()
        XCTAssertFalse(names.contains { $0.hasPrefix("sim_") }, "\(names)")
        let refused = await call("sim_devices")
        XCTAssertTrue(isError(refused) && text(refused).contains("Settings ▸ Browser ▸ Simulator"), text(refused))
    }

    func testEveryToolIsClassed() {
        for tool in SimulatorMCP.tools + SimulatorMCP.inputTools {
            let name = tool["name"] as? String ?? ""
            XCTAssertNotNil(MCPToolAnnotations.table[name], name)
        }
        XCTAssertTrue(MCPToolAnnotations.hints(for: "sim_screenshot").readOnly)
        XCTAssertFalse(MCPToolAnnotations.hints(for: "sim_tap").readOnly)
    }

    func testDevicesMarkTheOneTheColumnShows() async {
        let said = text(await call("sim_devices"))
        XCTAssertTrue(said.contains("* \(other.udid)  iPad Air — iOS 26.2  booted"), said)
        XCTAssertTrue(said.contains("  \(shut.udid)  iPhone 16e — iOS 18.6  shut down"), said)
        XCTAssertTrue(said.contains("sim_tap and sim_type are off"), said)
        XCTAssertTrue(fake.ran.isEmpty)
    }

    func testTheShownDeviceElseTheFirstBootedIsActedOn() {
        let scene = SimulatorAgentScene(screen: screen)
        XCTAssertEqual(SimulatorMCP.defaultDevice([booted, other], scene: scene), other)
        screen.shownDevice = shut
        XCTAssertEqual(SimulatorMCP.defaultDevice([booted, other, shut], scene: scene), booted)
        XCTAssertNil(SimulatorMCP.defaultDevice([shut], scene: scene))
    }

    func testAScreenshotIsMaskedByTheTabsSecrets() async throws {
        let answer = await call("sim_screenshot")
        let content = (answer["result"] as? [String: Any])?["content"] as? [[String: Any]] ?? []
        XCTAssertEqual(content.first?["type"] as? String, "image")
        XCTAssertEqual(content.first?["mimeType"] as? String, "image/png")
        XCTAssertTrue(text(answer).contains("iPad Air — iOS 26.2, 60×130 px"), text(answer))
        XCTAssertEqual(masked.last ?? nil, ["s3cr3t-value"])
        XCTAssertEqual(fake.ran.last, ["simctl", "io", other.udid, "screenshot", "--type", "png"])
        Settings.shared.set("browser.agentScreenshotMasking", .bool(false))
        _ = await call("sim_screenshot")
        XCTAssertNil(masked.last ?? ["not nil"])
    }

    func testAMaskingFailureSendsNoPicture() async {
        SimulatorMCP.mask = { _, _ in throw ScreenshotOCR.Failure.unreadable }
        let answer = await call("sim_screenshot")
        XCTAssertTrue(isError(answer) && text(answer).contains("No screenshot left Overterm"), text(answer))
    }

    func testAProductionTabsScreenshotIsAskedFirst() async {
        production = true
        var asked: [WriteConfirmation] = []
        SimulatorMCP.ask = {
            asked.append($0); return nil
        }
        let declined = await call("sim_screenshot")
        XCTAssertTrue(isError(declined) && text(declined).contains("declined"), text(declined))
        XCTAssertEqual(asked.count, 1)
        XCTAssertTrue(asked.first?.production == true)
        XCTAssertFalse(fake.ran.contains { $0.contains("screenshot") }, "nothing taken before the answer")
        SimulatorMCP.ask = { _ in "" }
        let allowed = await call("sim_screenshot")
        XCTAssertFalse(isError(allowed), text(allowed))
    }

    func testTheVerbsAreSimctlLinesOnTheDevice() async {
        _ = await call("sim_open_url", ["url": "myapp://orders/1"])
        _ = await call("sim_open_url", ["url": "localhost:3000", "device": booted.udid])
        _ = await call("sim_launch", ["bundle_id": "com.example.shop"])
        _ = await call("sim_terminate", ["bundle_id": "com.example.shop"])
        _ = await call("sim_appearance", ["appearance": "dark"])
        XCTAssertEqual(
            fake.ran,
            [
                ["simctl", "openurl", other.udid, "myapp://orders/1"], ["simctl", "openurl", booted.udid, "http://localhost:3000"],
                ["simctl", "launch", other.udid, "com.example.shop"], ["simctl", "terminate", other.udid, "com.example.shop"],
                ["simctl", "ui", other.udid, "appearance", "dark"],
            ])
        fake.refusal = "No such app\nmore"
        let refused = await call("sim_launch", ["bundle_id": "com.example.gone"])
        XCTAssertTrue(isError(refused) && text(refused) == "Couldn't launch com.example.gone: No such app", text(refused))
    }

    func testBadArgumentsReachNoSimctl() async {
        for (name, arguments) in [
            ("sim_open_url", ["url": "file:///etc/passwd"]), ("sim_open_url", ["url": "javascript:alert(1)"]), ("sim_open_url", ["url": "--erase"]),
            ("sim_launch", ["bundle_id": "-x"]), ("sim_launch", ["bundle_id": "shop"]), ("sim_launch", ["bundle_id": "com.example;rm"]),
            ("sim_terminate", [:]), ("sim_appearance", ["appearance": "sepia"]), ("sim_launch", ["bundle_id": "com.example.shop", "device": "booted"]),
        ] as [(String, [String: Any])] {
            let answer = await call(name, arguments)
            XCTAssertTrue(isProtocolError(answer), "\(name) \(arguments): \(answer)")
        }
        let unknown = await call("sim_launch", ["bundle_id": "com.example.shop", "device": "00000000-0000-0000-0000-000000000000"])
        XCTAssertTrue(isError(unknown) && text(unknown).contains("No simulator"), text(unknown))
        let down = await call("sim_launch", ["bundle_id": "com.example.shop", "device": shut.udid])
        XCTAssertTrue(isError(down) && text(down).contains("isn't booted"), text(down))
        XCTAssertTrue(fake.ran.isEmpty, "\(fake.ran)")
    }

    func testNothingBootedIsSaidNotBooted() async {
        fake.listed = [shut]
        let answer = await call("sim_launch", ["bundle_id": "com.example.shop"])
        XCTAssertTrue(isError(answer) && text(answer) == SimulatorMCP.noneBooted, text(answer))
        XCTAssertTrue(fake.ran.isEmpty)
    }

    func testTapAndTypeReachOnlyALiveSimulator() async {
        let refused = await call("sim_tap", ["x": 0.5, "y": 0.5])
        XCTAssertTrue(isError(refused) && text(refused) == SimulatorMCP.liveRefusal, text(refused))
        screen.takesInput = true
        let tapped = await call("sim_tap", ["x": 0.25, "y": 1])
        XCTAssertFalse(isError(tapped), text(tapped))
        XCTAssertEqual(screen.taps, [CGPoint(x: 0.25, y: 1)])
        let outside = await call("sim_tap", ["x": 1.5, "y": 0.5])
        XCTAssertTrue(isProtocolError(outside))
        _ = await call("sim_type", ["text": "Hi!\n"])
        XCTAssertEqual(
            screen.typed,
            [.init(code: 4, shift: true), .init(code: 34), .init(code: 18, shift: true), .init(code: 36)])
        let accented = await call("sim_type", ["text": "café"])
        XCTAssertTrue(isProtocolError(accented))
    }

    func testStrokesAndChecksArePure() {
        XCTAssertTrue(SimulatorAgentInput.isUDID(booted.udid))
        XCTAssertFalse(SimulatorAgentInput.isUDID("booted"))
        XCTAssertEqual(SimulatorAgentInput.bundleID(" com.example.Shop-2 "), "com.example.Shop-2")
        XCTAssertNil(SimulatorAgentInput.bundleID("com..example"))
        XCTAssertEqual(SimulatorAgentInput.url("https://example.com/a?b=1"), .open("https://example.com/a?b=1"))
        if case .open = SimulatorAgentInput.url("data:text/html,hi") { XCTFail("data: opened") }
        if case .success = SimulatorAgentInput.strokes(for: String(repeating: "a", count: 501)) { XCTFail("past the limit") }
        XCTAssertEqual(SimulatorAgentInput.ratio(0), 0)
        XCTAssertNil(SimulatorAgentInput.ratio(-0.1))
        XCTAssertNil(SimulatorAgentInput.ratio("0.5"))
    }

    func testTheAskAgentBriefNamesTheDeviceAndKeepsItsScreen() async throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-sim-brief-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let brief = await SimulatorMCP.brief(scene: SimulatorAgentScene(screen: screen, secretValues: ["x"]), masking: true, folder: folder)
        let text = try XCTUnwrap(brief)
        XCTAssertTrue(text.contains("Simulator: iPad Air") && text.contains("OS: iOS 26.2") && text.contains("UDID: \(other.udid)"), text)
        let path = try XCTUnwrap(text.split(separator: "\n").first { $0.hasPrefix("Screenshot: ") }?.dropFirst("Screenshot: ".count))
        XCTAssertTrue(FileManager.default.fileExists(atPath: String(path)))
        XCTAssertEqual(masked.last ?? nil, ["x"])
        fake.listed = [shut]
        let none = await SimulatorMCP.brief(scene: SimulatorAgentScene(), masking: true, folder: folder)
        XCTAssertNil(none)
    }
}
