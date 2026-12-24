#if E2E
import AppKit
import ObjectiveC

/// A run's own keys only. Its window can end up in front while a person
/// types elsewhere, and their words then press the app's keys: a scenario
/// failed in dozens of checks that way. A key made in this process carries
/// its pid; the keyboard's doesn't. Kept off in `sendEvent`, before the
/// local monitors, which AppKit calls in no order.
@MainActor
enum E2ERealKeys {
    /// How many key events were kept from the run; never which.
    private(set) static var kept = 0
    private static var installed = false

    static func keepOut() {
        guard !installed,
            let sent = class_getInstanceMethod(NSApplication.self, #selector(NSApplication.sendEvent(_:))),
            let sifted = class_getInstanceMethod(NSApplication.self, #selector(NSApplication.overtermE2ESendEvent(_:)))
        else { return }
        installed = true
        method_exchangeImplementations(sent, sifted)
    }

    /// Whether `event` is a key this process didn't make.
    static func isAnothers(_ event: NSEvent) -> Bool {
        guard event.type == .keyDown || event.type == .keyUp || event.type == .flagsChanged, let source = event.cgEvent else { return false }
        return source.getIntegerValueField(.eventSourceUnixProcessID) != Int64(getpid())
    }

    static func keep() {
        kept += 1
        if kept == 1 {
            print("E2E INFO a key pressed on the keyboard reached the run's window: such keys are ignored")
            fflush(stdout)
        }
    }
}

extension NSApplication {
    /// `sendEvent` once `keepOut` exchanged them: this name is then AppKit's own.
    @objc func overtermE2ESendEvent(_ event: NSEvent) {
        if E2ERealKeys.isAnothers(event) { return E2ERealKeys.keep() }
        overtermE2ESendEvent(event)
    }
}

extension E2ERunner {
    /// The sieve itself: a key marked as the keyboard's never arrives, the run's own does.
    func realKeysAreKeptOut() {
        var arrived = 0
        let monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { _ in
            arrived += 1
            return nil
        }
        defer { if let monitor { NSEvent.removeMonitor(monitor) } }
        // F20: no key of the app's.
        guard
            let own = NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: window.windowNumber, context: nil, characters: "\u{F717}",
                charactersIgnoringModifiers: "\u{F717}", isARepeat: false, keyCode: 90),
            let copy = own.cgEvent?.copy()
        else { return check("a key to press", false) }
        copy.setIntegerValueField(.eventSourceUnixProcessID, value: 0)
        guard let anothers = NSEvent(cgEvent: copy) else { return check("the keyboard's key", false) }
        let before = E2ERealKeys.kept
        NSApp.sendEvent(anothers)
        check("a key of the keyboard's never reaches the run", arrived == 0 && E2ERealKeys.kept == before + 1, "\(arrived) \(E2ERealKeys.kept)")
        NSApp.sendEvent(own)
        check("the run's own does", arrived == 1, "\(arrived)")
    }
}
#endif
