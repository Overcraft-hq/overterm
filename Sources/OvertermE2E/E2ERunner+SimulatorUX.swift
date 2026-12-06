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
