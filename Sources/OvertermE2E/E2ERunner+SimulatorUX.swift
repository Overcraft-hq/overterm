#if E2E
import AppKit

/// The simulator's UX items (issue-tracker#78), run inside the `simulator`
/// scenario. Only booted devices are ever picked: a test never boots one.
extension E2ERunner {
    /// BROW-U9: a picked device holds across the picker's reads and is
    /// remembered; with two booted, the second picked stays.
    func simulatorPickChecks(_ simulator: SimulatorViewController) async {
        let booted = simulator.devices.filter(\.isBooted)
        guard let last = booted.last else { return }
        simulator.pick(last.udid)
        check("a booted device picked is shown", simulator.selected?.udid == last.udid, simulator.selected?.label ?? "none")
        check(
            "…and remembered", AppEnvironment.defaults.string(forKey: SimulatorViewController.pickedKey) == last.udid,
            AppEnvironment.defaults.string(forKey: SimulatorViewController.pickedKey) ?? "nothing")
        guard booted.count > 1 else { return note("one booted simulator: the second pick's hold isn't tried here") }
        // The list is read again every 3 s; the first booted used to win there.
        await pause(4)
        check("…and still shown after the list is read again", simulator.selected?.udid == last.udid, simulator.selected?.label ?? "none")
        simulator.pick(booted[0].udid)
    }

    /// BROW-U11: the screen tells VoiceOver which device and whether it is
    /// live; Device ▸ offers Lock and App Switcher exactly when the device
    /// takes input, Appearance for a booted one. Nothing is pressed: the
    /// device is the person's.
    func simulatorDeviceMenuChecks(_ simulator: SimulatorViewController) async {
        guard let device = simulator.selected, device.isBooted else { return }
        check(
            "the screen names its device to VoiceOver", simulator.display.accessibilityLabel()?.contains(device.name) == true,
            simulator.display.accessibilityLabel() ?? "none")
        check("…and says whether it is live", simulator.display.accessibilityValue() as? String != nil, "\(simulator.display.accessibilityValue() as Any)")
        let menu = simulator.deviceMenu()
        func item(_ id: String) -> NSMenuItem? { menu.items.first { $0.identifier?.rawValue == id } }
        check(
            "Device ▸ Lock and App Switcher follow whether the device takes input",
            item("simulatorMenuLock")?.isEnabled == simulator.takesInput && item("simulatorMenuAppSwitcher")?.isEnabled == simulator.takesInput)
        check("…and Appearance is there for a booted device", item("simulatorMenuDark")?.isEnabled == true && item("simulatorMenuLight")?.isEnabled == true)
        check("the toolbar's Device button is live", simulator.deviceMenuButton.isEnabled)
        // BROW-G3: a live device that drops taps from here says so, and what still works.
        if simulator.mirrorStatus == .live, !simulator.takesInput {
            check("a device that ignores taps says what still works", simulator.noteText == SimulatorViewController.ignoresTapsNote, simulator.noteText)
        }
    }

    /// BROW-G11: Device ▸ Open URL…, Install App…, Launch App… and
    /// Terminate are simctl lines, recorded here and never run — a test
    /// never touches a device.
    func simulatorAppVerbChecks(_ simulator: SimulatorViewController) async {
        var ran: [[String]] = []
        var refuse: String?
        SimulatorControl.verbStandIn = { arguments in
            ran.append(arguments)
            return refuse
        }
        defer { SimulatorControl.verbStandIn = nil }
        let menu = simulator.deviceMenu()
        let ids = Set(menu.items.compactMap { $0.identifier?.rawValue })
        check(
            "Device ▸ has Open URL, Install, Launch and Terminate",
            ids.isSuperset(of: ["simulatorMenuOpenURL", "simulatorMenuInstall", "simulatorMenuLaunch", "simulatorMenuTerminate"]), "\(ids)")
        check(
            "an address typed bare opens as http",
            SimulatorControl.openableURL("localhost:3000/a") == "http://localhost:3000/a"
                && SimulatorControl.openableURL("myapp://open") == "myapp://open",
            SimulatorControl.openableURL("localhost:3000/a") ?? "nil")
        let udid = "OVERTERM-E2E-RECORDED"
        simulator.perform(.openURL("http://localhost:3000/"), udid: udid)
        simulator.perform(.launch("com.example.shop"), udid: udid)
        check(
            "they are simctl lines on the device",
            await eventually(3) {
                ran == [["simctl", "openurl", udid, "http://localhost:3000/"], ["simctl", "launch", udid, "com.example.shop"]]
            }, "\(ran)")
        let terminate = simulator.deviceMenu().items.first { $0.identifier?.rawValue == "simulatorMenuTerminate" }
        check("Terminate names the app launched last", terminate?.title == "Terminate com.example.shop", terminate?.title ?? "none")
        refuse = "No such app"
        simulator.perform(.terminate("com.example.shop"), udid: udid)
        check(
            "a refusal is said in the note line, in simctl's words",
            await eventually(3) { simulator.noteText == "Couldn't terminate com.example.shop: No such app" }, simulator.noteText)
    }

    /// BROW-N6: Device ▸'s settings — content size, Increase Contrast, the
    /// status bar, a push, the location, privacy, Shut Down and Erase — are
    /// simctl lines on a device that doesn't exist, recorded here and never
    /// run; Erase only once the device's name is typed.
    func simulatorSettingChecks(_ simulator: SimulatorViewController) async {
        var ran: [[String]] = []
        var refuse: String?
        SimulatorControl.verbStandIn = { arguments in
            ran.append(arguments)
            return refuse
        }
        defer { SimulatorControl.verbStandIn = nil }
        let menu = simulator.deviceMenu()
        let ids = Set(menu.items.compactMap { $0.identifier?.rawValue })
        let wanted: Set<String> = [
            "simulatorMenuContentSize", "simulatorMenuContrast", "simulatorMenuStatusBarOverride", "simulatorMenuStatusBarClear", "simulatorMenuPush",
            "simulatorMenuLocation", "simulatorMenuLocationClear", "simulatorMenuPrivacy", "simulatorMenuShutdown", "simulatorMenuErase",
        ]
        check("Device ▸ has the device's settings", ids.isSuperset(of: wanted), "\(wanted.subtracting(ids))")
        let sizes = menu.items.first { $0.identifier?.rawValue == "simulatorMenuContentSize" }?.submenu?.items.count
        check("…Content Size with simctl's twelve sizes", sizes == 12, "\(sizes ?? 0)")
        let erase = menu.items.first { $0.identifier?.rawValue == "simulatorMenuErase" }
        if let shown = simulator.selected {
            check(
                "Erase is offered only for a device that is shut down, and says why otherwise",
                erase?.isEnabled == !shown.isBooted && (erase?.toolTip != nil) == shown.isBooted, erase?.toolTip ?? "no tip")
        }

        let device = SimulatorDevice(udid: "OVERTERM-E2E-RECORDED", name: "Recorded Phone", runtime: "iOS 26.2", isBooted: false)
        let udid = device.udid
        simulator.apply(.contentSize(.extraLarge), to: device)
        simulator.apply(.increaseContrast(true), to: device)
        simulator.apply(.statusBarOverride, to: device)
        simulator.apply(.statusBarClear, to: device)
        if let place = SimulatorSetting.coordinate("41.0082, 28.9784") {
            simulator.apply(.location(latitude: place.latitude, longitude: place.longitude), to: device)
        }
        simulator.apply(.locationClear, to: device)
        simulator.privacy(.grant, .photos, bundleTyped: "com.example.shop", to: device)
        simulator.privacy(.reset, .all, bundleTyped: "", to: device)
        simulator.apply(.shutdown, to: device)
        let lines: [[String]] = [
            ["simctl", "ui", udid, "content_size", "extra-large"],
            ["simctl", "ui", udid, "increase_contrast", "enabled"],
            ["simctl", "status_bar", udid, "override"] + SimulatorSetting.tidyStatusBar,
            ["simctl", "status_bar", udid, "clear"],
            ["simctl", "location", udid, "set", "41.0082,28.9784"],
            ["simctl", "location", udid, "clear"],
            ["simctl", "privacy", udid, "grant", "photos", "com.example.shop"],
            ["simctl", "privacy", udid, "reset", "all"],
            ["simctl", "shutdown", udid],
        ]
        check("each setting is one simctl line on the device", await eventually(3) { ran == lines }, "\(ran)")
        check("…and what it did is said in the note line", await eventually(3) { simulator.noteText == "Recorded Phone shut down" }, simulator.noteText)

        // Push: a .apns file of a checkout, found by the bounded search.
        let checkout = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-e2e-apns-\(UUID().uuidString)").resolvingSymlinksInPath()
        defer { try? FileManager.default.removeItem(at: checkout) }
        try? FileManager.default.createDirectory(at: checkout.appendingPathComponent("push"), withIntermediateDirectories: true)
        try? FileManager.default.createDirectory(at: checkout.appendingPathComponent("node_modules/x"), withIntermediateDirectories: true)
        try? Data(#"{"aps":{"alert":"hi"}}"#.utf8).write(to: checkout.appendingPathComponent("push/bare.apns"))
        try? Data(#"{"aps":{"alert":"hi"},"Simulator Target Bundle":"com.example.shop"}"#.utf8).write(to: checkout.appendingPathComponent("push/aimed.apns"))
        try? Data(#"{"aps":{}}"#.utf8).write(to: checkout.appendingPathComponent("node_modules/x/dep.apns"))
        let found = await SimulatorViewController.apnsFiles(in: checkout)
        check(
            "Push… finds the checkout's .apns files, not its dependencies'", found.map(\.lastPathComponent) == ["aimed.apns", "bare.apns"],
            "\(found.map(\.path))")
        ran = []
        if found.count == 2 {
            simulator.push(found[1], bundleTyped: "", to: device)
            check(
                "a payload naming no app asks for the bundle identifier, and nothing is pushed",
                simulator.noteText.contains("Simulator Target Bundle") && ran.isEmpty, simulator.noteText)
            simulator.push(found[1], bundleTyped: "com.example.shop", to: device)
            simulator.push(found[0], bundleTyped: "", to: device)
            check(
                "a push is one simctl line, the app named only where the file doesn't",
                await eventually(3) { ran == [["simctl", "push", udid, "com.example.shop", found[1].path], ["simctl", "push", udid, found[0].path]] }, "\(ran)")
        }

        // Erase: asked with the device's name typed.
        ran = []
        let question = SimulatorViewController.eraseQuestion(device)
        check("Erase asks for the device's name typed, and Return is Cancel's", question.typedName == device.name && question.destroys)
        check("Shut Down is asked, nothing typed", SimulatorViewController.shutdownQuestion(device).typedName == nil)
        check("a wrong name erases nothing", !simulator.erase(device, typed: "Recorded") && !simulator.erase(device, typed: ""))
        await pause(0.3)
        check("…no line at all", ran.isEmpty, "\(ran)")
        check("the name typed erases", simulator.erase(device, typed: device.name))
        check("…with one simctl line", await eventually(3) { ran == [["simctl", "erase", udid]] }, "\(ran)")

        refuse = "Invalid device: \(udid)\nmore"
        simulator.apply(.statusBarClear, to: device)
        check(
            "a refusal is said in the note line, simctl's first line",
            await eventually(3) { simulator.noteText == "Couldn't clear the status bar: Invalid device: \(udid)" }, simulator.noteText)

        // The ticks: what simctl ui prints, answered here by a stand-in.
        var state = SimulatorSetting.UIState()
        state.set(.appearance, "dark\n")
        state.set(.contentSize, "extra-large\n")
        state.set(.increaseContrast, "enabled\n")
        check("what simctl ui prints is what the menu ticks", state.isDark == true && state.size == .extraLarge && state.contrast == true)
    }

    /// BROW-U2: presenting shuts the column even on the simulator — and
    /// with the browser switched off — and brings the simulator back after.
    func simulatorPresentationChecks(_ column: BrowserColumnController) async {
        app.toggleSimulator(nil)
        check("the simulator is up to present over", await eventually(3) { self.app.browserItem?.isCollapsed == false && column.mode == .simulator })
        app.togglePresentation(nil)
        check(
            "presenting shuts the column, the simulator with it",
            await eventually(3) { self.app.browserItem?.isCollapsed == true && !column.simulator.isActive }, "\(column.mode)")
        app.togglePresentation(nil)
        check(
            "…and the simulator comes back after, not the browser",
            await eventually(3) { self.app.browserItem?.isCollapsed == false && column.mode == .simulator && column.simulator.isActive })
        Settings.shared.set("browser.enabled", .bool(false))
        app.togglePresentation(nil)
        check("with the browser off, presenting still shuts the simulator", await eventually(3) { self.app.browserItem?.isCollapsed == true })
        app.togglePresentation(nil)
        check("…and brings it back", await eventually(3) { self.app.browserItem?.isCollapsed == false && column.mode == .simulator })
        Settings.shared.set("browser.enabled", nil)
        app.toggleSimulator(nil)
        _ = await eventually(3) { self.app.browserItem?.isCollapsed == true }
    }

    /// BROW-U10: a boot says it is under way and, when simctl refuses, what
    /// it said. The device asked for doesn't exist, so nothing boots.
    func simulatorBootChecks(_ simulator: SimulatorViewController) async {
        let nowhere = SimulatorDevice(udid: "OVERTERM-E2E-NO-SUCH-DEVICE", name: "Nowhere", runtime: "iOS 26.2", isBooted: false)
        let showing = simulator.selected?.isBooted == true
        simulator.boot(nowhere)
        if !showing { check("while a boot runs the pane says so, no Boot button", simulator.isBootingShown) }
        check(
            "a boot simctl refuses is said, in its words", await eventually(30) { simulator.bootRefusal?.hasPrefix("Couldn't boot Nowhere:") == true },
            simulator.bootRefusal ?? "nothing said")
        check("…and the pane no longer says it is booting", !simulator.isBootingShown && simulator.booting == nil)
    }
}
#endif
