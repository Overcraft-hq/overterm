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
        box.action = action
        var type = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        InstallEventHandler(GetApplicationEventTarget(), Self.handler(), 1, &type, Unmanaged.passUnretained(box).toOpaque(), &handlerRef)
        // 'OVTC'
        let id = EventHotKeyID(signature: OSType(0x4F56_5443), id: 1)
        let status = RegisterEventHotKey(code, combo.carbonModifiers, id, GetApplicationEventTarget(), 0, &hotKey)
        guard status == noErr, hotKey != nil else {
            unregister()
            return .taken(status)
        }
        return .registered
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
