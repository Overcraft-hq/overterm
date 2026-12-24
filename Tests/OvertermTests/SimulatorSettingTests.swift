import AppKit
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermSimulator

/// BROW-N6: Device ▸'s settings are `simctl` lines made by a pure type,
/// what a person typed checked first; nothing here runs `simctl` — the
/// view controller's lines go to a recorder.
final class SimulatorSettingTests: XCTestCase {
    private let udid = "ABC"

    func testEachSettingIsOneSimctlLine() {
        XCTAssertEqual(SimulatorSetting.appearance(dark: true).arguments(udid), ["simctl", "ui", "ABC", "appearance", "dark"])
        XCTAssertEqual(SimulatorSetting.appearance(dark: false).arguments(udid), ["simctl", "ui", "ABC", "appearance", "light"])
        XCTAssertEqual(
            SimulatorSetting.contentSize(.accessibilityExtraLarge).arguments(udid), ["simctl", "ui", "ABC", "content_size", "accessibility-extra-large"])
        XCTAssertEqual(SimulatorSetting.increaseContrast(true).arguments(udid), ["simctl", "ui", "ABC", "increase_contrast", "enabled"])
        XCTAssertEqual(SimulatorSetting.increaseContrast(false).arguments(udid), ["simctl", "ui", "ABC", "increase_contrast", "disabled"])
        XCTAssertEqual(
            SimulatorSetting.statusBarOverride.arguments(udid),
            [
                "simctl", "status_bar", "ABC", "override", "--time", "9:41", "--dataNetwork", "wifi", "--wifiMode", "active", "--wifiBars", "3",
                "--cellularMode", "active", "--cellularBars", "4", "--batteryState", "charged", "--batteryLevel", "100",
            ])
        XCTAssertEqual(SimulatorSetting.statusBarClear.arguments(udid), ["simctl", "status_bar", "ABC", "clear"])
        XCTAssertEqual(SimulatorSetting.push(file: "/r/a b.apns", bundle: nil).arguments(udid), ["simctl", "push", "ABC", "/r/a b.apns"])
        XCTAssertEqual(
            SimulatorSetting.push(file: "/r/a.apns", bundle: "com.example.shop").arguments(udid), ["simctl", "push", "ABC", "com.example.shop", "/r/a.apns"])
        XCTAssertEqual(
            SimulatorSetting.location(latitude: 41.0082, longitude: 28.9784).arguments(udid), ["simctl", "location", "ABC", "set", "41.0082,28.9784"])
        XCTAssertEqual(SimulatorSetting.locationClear.arguments(udid), ["simctl", "location", "ABC", "clear"])
        XCTAssertEqual(
            SimulatorSetting.privacy(.grant, .photosAdd, bundle: "com.example.shop").arguments(udid),
            ["simctl", "privacy", "ABC", "grant", "photos-add", "com.example.shop"])
        XCTAssertEqual(SimulatorSetting.privacy(.reset, .all, bundle: nil).arguments(udid), ["simctl", "privacy", "ABC", "reset", "all"])
        XCTAssertEqual(SimulatorSetting.shutdown.arguments(udid), ["simctl", "shutdown", "ABC"])
        XCTAssertEqual(SimulatorSetting.erase.arguments(udid), ["simctl", "erase", "ABC"])
    }

    func testSimctlsOwnWordsForSizesAndServices() {
        XCTAssertEqual(
            SimulatorSetting.ContentSize.allCases.map(\.rawValue),
            [
                "extra-small", "small", "medium", "large", "extra-large", "extra-extra-large", "extra-extra-extra-large", "accessibility-medium",
                "accessibility-large", "accessibility-extra-large", "accessibility-extra-extra-large", "accessibility-extra-extra-extra-large",
            ])
        XCTAssertEqual(
            SimulatorSetting.PrivacyService.allCases.map(\.rawValue),
            [
                "all", "calendar", "contacts-limited", "contacts", "location", "location-always", "photos-add", "photos", "media-library", "microphone",
                "motion", "reminders", "siri",
            ])
        XCTAssertEqual(SimulatorSetting.PrivacyAction.allCases.map(\.rawValue), ["grant", "revoke", "reset"])
        XCTAssertEqual(SimulatorSetting.ContentSize.extraLarge.title, "Extra Large")
        XCTAssertEqual(SimulatorSetting.ContentSize.large.title, "Large (the default)")
    }

    func testWhatEachNeedsAndSays() {
        XCTAssertFalse(SimulatorSetting.erase.needsBooted, "simctl erases only a device that is shut down")
        XCTAssertTrue(SimulatorSetting.shutdown.needsBooted)
        XCTAssertTrue(SimulatorSetting.shutdown.changesDevices && SimulatorSetting.erase.changesDevices)
        XCTAssertFalse(SimulatorSetting.statusBarClear.changesDevices)
        XCTAssertTrue(SimulatorSetting.increaseContrast(true).changesUI)
        XCTAssertFalse(SimulatorSetting.locationClear.changesUI)
        XCTAssertEqual(SimulatorSetting.erase.timeout, 120)
        XCTAssertEqual(SimulatorSetting.statusBarClear.timeout, 20)
        XCTAssertEqual(SimulatorSetting.erase.done(on: "iPhone 17"), "iPhone 17 erased")
        XCTAssertEqual(SimulatorSetting.location(latitude: -33.5, longitude: 151).done(on: "iPhone 17"), "iPhone 17: location set to -33.5, 151")
        XCTAssertEqual(SimulatorSetting.push(file: "/r/n/hello.apns", bundle: nil).failure, "Couldn't push hello.apns")
        XCTAssertEqual(SimulatorSetting.privacy(.reset, .all, bundle: nil).done(on: "iPad"), "iPad: reset all — every app")
    }

    func testCoordinatesAreCheckedBeforeTheyAreArguments() {
        XCTAssertEqual(SimulatorSetting.coordinate("41.0082, 28.9784")?.latitude, 41.0082)
        XCTAssertEqual(SimulatorSetting.coordinate("41.0082, 28.9784")?.longitude, 28.9784)
        XCTAssertEqual(SimulatorSetting.coordinate(" -33.86 151.2 ")?.longitude, 151.2)
        XCTAssertEqual(SimulatorSetting.coordinate("90,-180")?.latitude, 90)
        for bad in ["", "41", "91, 0", "0, 181", "a, b", "1, 2, 3", "nan, 0", "1e1, 0", "0x10, 0", "inf, 0", "--set, 1", "., 1"] {
            XCTAssertNil(SimulatorSetting.coordinate(bad), bad)
        }
        XCTAssertEqual(SimulatorSetting.degrees(41.0), "41")
        XCTAssertEqual(SimulatorSetting.degrees(-0.00001), "-0.00001")
        XCTAssertEqual(SimulatorSetting.degrees(0.0000001), "0", "no exponent, six places")
        XCTAssertEqual(SimulatorSetting.degrees(28.97840), "28.9784")
    }

    func testABundleIdentifierIsNeverAnOption() {
        XCTAssertEqual(SimulatorSetting.bundleIdentifier("  com.example.shop-dev_2 "), "com.example.shop-dev_2")
        for bad in ["", " ", "-rf", "--all", "com.example shop", "com/example", "com.exämple", ".hidden", "a;b", String(repeating: "a", count: 156)] {
            XCTAssertNil(SimulatorSetting.bundleIdentifier(bad), bad)
        }
    }

    func testWhatSimctlPrintsTicksTheMenu() {
        var state = SimulatorSetting.UIState()
        state.set(.appearance, "dark\n")
        state.set(.contentSize, "extra-large\n")
        state.set(.increaseContrast, "enabled\n")
        XCTAssertEqual(state.isDark, true)
        XCTAssertEqual(state.size, .extraLarge)
        XCTAssertEqual(state.contrast, true)
        state.set(.appearance, "unsupported")
        state.set(.increaseContrast, nil)
        state.set(.contentSize, "An error was encountered")
        XCTAssertNil(state.isDark)
        XCTAssertNil(state.contrast)
        XCTAssertNil(state.size)
        XCTAssertEqual(SimulatorSetting.Reading.contentSize.arguments(udid), ["simctl", "ui", "ABC", "content_size"])
        XCTAssertEqual(SimulatorSetting.Reading.allCases.map(\.rawValue), ["appearance", "content_size", "increase_contrast"])
        XCTAssertEqual(SimulatorSetting.firstLine("\n  Invalid device: ABC  \nmore\n"), "Invalid device: ABC")
        XCTAssertEqual(SimulatorSetting.firstLine(String(repeating: "x", count: 300)).count, 200)
    }

    func testAPushPayloadIsReadBeforeItIsPushed() {
        func target(_ json: String) -> Result<String?, SimulatorPush.Problem> { SimulatorPush.targetBundle(of: Data(json.utf8)) }
        XCTAssertEqual(target(#"{"aps":{"alert":"hi"},"Simulator Target Bundle":"com.example.shop"}"#), .success("com.example.shop"))
        XCTAssertEqual(target(#"{"aps":{"alert":"hi"}}"#), .success(nil))
        XCTAssertEqual(target(#"{"aps":{},"Simulator Target Bundle":"--all"}"#), .success(nil), "a target that isn't an identifier is asked for")
        XCTAssertEqual(target(#"{"alert":"hi"}"#), .failure(.noAps))
        XCTAssertEqual(target("[1]"), .failure(.notAnObject))
        XCTAssertEqual(target("not json"), .failure(.notAnObject))
        let big = #"{"aps":{"alert":""# + String(repeating: "a", count: 4096) + #""}}"#
        XCTAssertEqual(target(big), .failure(.tooLarge(big.utf8.count)))
        XCTAssertEqual(SimulatorPush.Problem.noAps.said, "has no \"aps\" key")
    }

    func testTheApnsSearchIsBoundedAndNeverTheHomeFolder() throws {
        let fm = FileManager.default
        let base = fm.temporaryDirectory.appendingPathComponent("overterm-apns-\(UUID().uuidString)").resolvingSymlinksInPath()
        defer { try? fm.removeItem(at: base) }
        let checkout = base.appendingPathComponent("home/work/shop")
        func write(_ path: String) throws {
            let file = checkout.appendingPathComponent(path)
            try fm.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            try Data("{}".utf8).write(to: file)
        }
        try write("push/hello.apns")
        try write("a.APNS")
        try write("push/readme.md")
        try write("node_modules/dep/x.apns")
        try write(".hidden/y.apns")
        try write("1/2/3/deep.apns")
        try fm.createSymbolicLink(at: checkout.appendingPathComponent("link"), withDestinationURL: checkout.appendingPathComponent("push"))
        let home = base.appendingPathComponent("home")
        func names(_ root: URL, _ limits: SimulatorPush.Limits = .init()) -> [String] {
            SimulatorPush.files(in: root, home: home, limits: limits).map { $0.path.components(separatedBy: "/shop/").last ?? $0.path }
        }
        XCTAssertEqual(names(checkout), ["1/2/3/deep.apns", "a.APNS", "push/hello.apns"], "no dependencies, hidden folders or links")
        XCTAssertEqual(names(checkout, .init(depth: 1)), ["a.APNS", "push/hello.apns"], "no deeper than asked")
        XCTAssertEqual(names(checkout, .init(files: 1)).count, 1)
        XCTAssertEqual(names(checkout, .init(entries: 1)).count, 0, "an entry budget ends the search")
        XCTAssertTrue(SimulatorPush.files(in: home, home: home).isEmpty, "the home folder is no checkout")
        XCTAssertTrue(SimulatorPush.files(in: base, home: home).isEmpty, "nor a folder above it")
        XCTAssertTrue(SimulatorPush.files(in: URL(fileURLWithPath: "/"), home: home).isEmpty, "nor /")
    }

    @MainActor
    func testTheQuestionsForShutDownAndErase() {
        let device = SimulatorDevice(udid: "ABC", name: "iPhone 17 Pro", runtime: "iOS 26.2", isBooted: false)
        let erase = SimulatorViewController.eraseQuestion(device)
        XCTAssertEqual(erase.typedName, "iPhone 17 Pro", "the device's name typed")
        XCTAssertTrue(erase.destroys && erase.critical)
        XCTAssertTrue(erase.detail.contains("simctl erase ABC"))
        let shutdown = SimulatorViewController.shutdownQuestion(device)
        XCTAssertNil(shutdown.typedName)
        XCTAssertFalse(shutdown.destroys)
        XCTAssertTrue(shutdown.detail.contains("simctl shutdown ABC"))
    }

    /// The view controller's lines, heard by a recorder: Erase only with
    /// the name typed, privacy and push only with an app to name.
    @MainActor
    func testTheMenusLinesAreRecordedAndGuarded() async throws {
        var ran: [[String]] = []
        var refuse: String?
        SimulatorControl.verbStandIn = { arguments in
            ran.append(arguments)
            return refuse
        }
        defer { SimulatorControl.verbStandIn = nil }
        func settled(_ count: Int) async {
            for _ in 0..<200 where ran.count < count { try? await Task.sleep(nanoseconds: 10_000_000) }
        }
        let simulator = SimulatorViewController(chrome: ChromeTheme(background: .black, foreground: .white), background: .black)
        _ = simulator.view
        let device = SimulatorDevice(udid: "REC", name: "iPhone 17 Pro", runtime: "iOS 26.2", isBooted: false)

        simulator.apply(.statusBarOverride)
        XCTAssertFalse(simulator.erase(device, typed: "iPhone 17"), "not its name")
        XCTAssertFalse(simulator.erase(device, typed: ""))
        try await Task.sleep(nanoseconds: 50_000_000)
        XCTAssertEqual(ran, [], "no device shown, no name typed: nothing runs")

        XCTAssertTrue(simulator.erase(device, typed: " iPhone 17 Pro "))
        await settled(1)
        XCTAssertEqual(ran, [["simctl", "erase", "REC"]])
        XCTAssertEqual(simulator.noteText, "iPhone 17 Pro erased")

        simulator.privacy(.grant, .photos, bundleTyped: "", to: device)
        XCTAssertEqual(simulator.noteText, "Grant needs the app's bundle identifier")
        simulator.privacy(.grant, .photos, bundleTyped: "--all", to: device)
        XCTAssertEqual(simulator.noteText, "Not a bundle identifier: --all")
        simulator.privacy(.reset, .all, bundleTyped: "", to: device)
        simulator.privacy(.grant, .photos, bundleTyped: "com.example.shop", to: device)
        await settled(3)
        XCTAssertEqual(Array(ran.dropFirst()), [["simctl", "privacy", "REC", "reset", "all"], ["simctl", "privacy", "REC", "grant", "photos", "com.example.shop"]])

        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-push-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let bare = folder.appendingPathComponent("bare.apns")
        try Data(#"{"aps":{"alert":"hi"}}"#.utf8).write(to: bare)
        let aimed = folder.appendingPathComponent("aimed.apns")
        try Data(#"{"aps":{"alert":"hi"},"Simulator Target Bundle":"com.example.shop"}"#.utf8).write(to: aimed)
        let broken = folder.appendingPathComponent("broken.apns")
        try Data("{".utf8).write(to: broken)
        simulator.push(bare, bundleTyped: "", to: device)
        XCTAssertEqual(simulator.noteText, "bare.apns has no \"Simulator Target Bundle\": type the app's bundle identifier")
        simulator.push(broken, bundleTyped: "com.example.shop", to: device)
        XCTAssertEqual(simulator.noteText, "Couldn't push broken.apns: it isn't a JSON object")
        simulator.push(bare, bundleTyped: "com.example.shop", to: device)
        simulator.push(aimed, bundleTyped: "", to: device)
        await settled(5)
        XCTAssertEqual(
            Array(ran.dropFirst(3)), [["simctl", "push", "REC", "com.example.shop", bare.path], ["simctl", "push", "REC", aimed.path]])

        refuse = "An error was encountered processing the command (domain=NSPOSIXErrorDomain, code=3):\nNo such process\n"
        simulator.apply(.locationClear, to: device)
        await settled(6)
        for _ in 0..<200 where !simulator.noteText.hasPrefix("Couldn't") { try? await Task.sleep(nanoseconds: 10_000_000) }
        XCTAssertEqual(
            simulator.noteText, "Couldn't clear the location: An error was encountered processing the command (domain=NSPOSIXErrorDomain, code=3):",
            "simctl's first line")
        simulator.showStatusAgain()
        XCTAssertTrue(simulator.noteText.hasPrefix("Couldn't clear the location"), "the status said again leaves why")
    }

    /// Without a recorder an isolated run runs nothing: a test changes no device.
    @MainActor
    func testATestRunChangesNoDevice() async {
        SimulatorControl.verbStandIn = nil
        let said = await SimulatorControl.apply(.erase, on: "OVERTERM-NO-SUCH-DEVICE")
        XCTAssertEqual(said, "not run: a test changes no device")
        let read = await SimulatorControl.read(.appearance, on: "OVERTERM-NO-SUCH-DEVICE")
        XCTAssertNil(read)
    }
}
