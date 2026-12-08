import AppKit
import Carbon.HIToolbox

/// What registering the history's key came to.
package enum HotKeyResult: Equatable, Sendable {
    /// Nothing asked: the history is off.
    case off
    case registered
    /// The system refused it — another app holds the key (Raycast, Alfred
    /// and Signalbox take the same one): Carbon's status, said, never a
    /// key that silently does nothing.
    case taken(OSStatus)
    /// A key no virtual key code names.
    case unusable
}

/// Who takes a system-wide key: Carbon's (`CarbonHotKey`) in the app, a
/// recorder in an isolated run or a test (`RecordedHotKey`) — no key of
/// the person's is ever taken by a test.
@MainActor
package protocol HotKeyRegistering: AnyObject {
    func register(_ combo: KeyCombo, action: @escaping @MainActor () -> Void) -> HotKeyResult
    func unregister()
}

/// The key, through Carbon's `RegisterEventHotKey`: no Accessibility
/// needed (an event tap would). Its handler is built nonisolated
/// (`CarbonHotKey.handler`): Carbon calls it, not Swift.
@MainActor
package final class CarbonHotKey: HotKeyRegistering {
    private var hotKey: EventHotKeyRef?
    private var handlerRef: EventHandlerRef?
    private let box = HotKeyBox()

    package init() {}

    package func register(_ combo: KeyCombo, action: @escaping @MainActor () -> Void) -> HotKeyResult {
        unregister()
        guard let code = combo.virtualKeyCode else { return .unusable }
        // A shortcut of macOS's own on the key (Spotlight's, the input
        // source's): Carbon would take it anyway, and one of the two would
        // never see it.
        if HotKeyRegistration.systemHolds(code: code, modifiers: combo.carbonModifiers, in: Self.systemShortcuts()) {
            return .taken(OSStatus(eventHotKeyExistsErr))
        }
        box.action = action
        var type = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        InstallEventHandler(GetApplicationEventTarget(), Self.handler(), 1, &type, Unmanaged.passUnretained(box).toOpaque(), &handlerRef)
        // 'OVTC'
        let id = EventHotKeyID(signature: OSType(0x4F56_5443), id: 1)
        let status = RegisterEventHotKey(code, combo.carbonModifiers, id, GetApplicationEventTarget(), HotKeyRegistration.options, &hotKey)
        let result = HotKeyRegistration.result(status: status, registered: hotKey != nil)
        if result != .registered { unregister() }
        return result
    }

    /// macOS's own shortcuts (System Settings ▸ Keyboard ▸ Keyboard
    /// Shortcuts), as Carbon lists them.
    private static func systemShortcuts() -> [HotKeyRegistration.SystemShortcut] {
        var list: Unmanaged<CFArray>?
        guard CopySymbolicHotKeys(&list) == noErr, let array = list?.takeRetainedValue() as? [[String: Any]] else { return [] }
        return array.compactMap { entry in
            guard let code = (entry["kHISymbolicHotKeyCode"] as? NSNumber)?.uint32Value,
                let modifiers = (entry["kHISymbolicHotKeyModifiers"] as? NSNumber)?.uint32Value
            else { return nil }
            return HotKeyRegistration.SystemShortcut(code: code, modifiers: modifiers, enabled: (entry["kHISymbolicHotKeyEnabled"] as? NSNumber)?.boolValue ?? false)
        }
    }

    package func unregister() {
        if let hotKey { UnregisterEventHotKey(hotKey) }
        hotKey = nil
        if let handlerRef { RemoveEventHandler(handlerRef) }
        handlerRef = nil
        box.action = nil
    }

    /// Carbon's callback, made outside the main actor (CLAUDE.md: a closure
    /// written in a `@MainActor` type traps when the system calls it); the
    /// action is then run on the main actor.
    nonisolated private static func handler() -> EventHandlerUPP {
        { _, _, userData in
            guard let userData else { return noErr }
            let box = Unmanaged<HotKeyBox>.fromOpaque(userData).takeUnretainedValue()
            DispatchQueue.main.async { MainActor.assumeIsolated { box.fire() } }
            return noErr
        }
    }
}

/// What the key does, handed to Carbon as its handler's user data.
private final class HotKeyBox: @unchecked Sendable {
    @MainActor var action: (@MainActor () -> Void)?

    @MainActor func fire() { action?() }
}

/// How a registration is asked and read. Pure.
package enum HotKeyRegistration {
    /// Exclusive: without it Carbon registers a key another app already
    /// holds, and the clash is never known.
    package static let options = OptionBits(kEventHotKeyExclusive)

    /// Carbon's answer: anything but `noErr` with a reference is a key not taken
    /// (`eventHotKeyExistsErr` when another app holds it exclusively).
    package static func result(status: OSStatus, registered: Bool) -> HotKeyResult {
        status == noErr && registered ? .registered : .taken(status == noErr ? OSStatus(eventHotKeyExistsErr) : status)
    }

    /// One of macOS's own shortcuts.
    package struct SystemShortcut: Equatable, Sendable {
        package var code: UInt32
        package var modifiers: UInt32
        package var enabled: Bool

        package init(code: UInt32, modifiers: UInt32, enabled: Bool) {
            self.code = code
            self.modifiers = modifiers
            self.enabled = enabled
        }
    }

    /// Whether an enabled shortcut of macOS's is on the key: the same key
    /// code and the same ⌘ ⇧ ⌥ ⌃ (anything else in its mask set aside).
    package static func systemHolds(code: UInt32, modifiers: UInt32, in shortcuts: [SystemShortcut]) -> Bool {
        let mask = UInt32(cmdKey) | UInt32(shiftKey) | UInt32(optionKey) | UInt32(controlKey)
        return shortcuts.contains { $0.enabled && $0.code == code && $0.modifiers & mask == modifiers & mask }
    }
}

/// An isolated run's or a test's key: registrations recorded, never the
/// system's. `answer` is what the next registration gets (a scenario says
/// `.taken` to see the clash said); `fire()` is a press.
@MainActor
package final class RecordedHotKey: HotKeyRegistering {
    package var answer: HotKeyResult = .registered
    package private(set) var registered: KeyCombo?
    package private(set) var registrations: [KeyCombo] = []
    private var action: (@MainActor () -> Void)?

    package init() {}

    package func register(_ combo: KeyCombo, action: @escaping @MainActor () -> Void) -> HotKeyResult {
        registrations.append(combo)
        guard answer == .registered else {
            registered = nil
            return answer
        }
        registered = combo
        self.action = action
        return .registered
    }

    package func unregister() {
        registered = nil
        action = nil
    }

    package func fire() { action?() }
}

/// Accessibility, which pasting into another app needs (a synthetic
/// paste key is an event only a trusted app may post): read, and asked
/// for only when a paste fell back to a copy and the person pressed
/// Enable — never at launch. An isolated run's is never trusted and
/// never asks (`recorded`).
@MainActor
package struct AccessibilityAccess {
    package var isTrusted: @MainActor () -> Bool
    /// The system's prompt, then System Settings ▸ Privacy & Security ▸ Accessibility.
    package var request: @MainActor () -> Void

    package init(isTrusted: @escaping @MainActor () -> Bool, request: @escaping @MainActor () -> Void) {
        self.isTrusted = isTrusted
        self.request = request
    }

    package static let system = AccessibilityAccess(
        isTrusted: { AXIsProcessTrusted() },
        request: {
            // The key's literal: the global isn't Sendable under Swift 6.
            _ = AXIsProcessTrustedWithOptions(["AXTrustedCheckOptionPrompt": true] as CFDictionary)
            if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") { NSWorkspace.shared.open(url) }
        })
}
