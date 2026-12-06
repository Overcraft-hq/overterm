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
}
#endif
