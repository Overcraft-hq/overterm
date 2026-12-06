import Foundation

/// The keys an agent's `browser_press` can press (BROW-G7), as a page's
/// KeyboardEvent says them. Pure.
package enum BrowserKeys {
    package struct Event: Equatable, Sendable {
        package let key: String
        package let code: String
        package let keyCode: Int
    }

    private static let named: [String: Event] = [
        "enter": Event(key: "Enter", code: "Enter", keyCode: 13),
        "escape": Event(key: "Escape", code: "Escape", keyCode: 27),
        "tab": Event(key: "Tab", code: "Tab", keyCode: 9),
        "backspace": Event(key: "Backspace", code: "Backspace", keyCode: 8),
        "delete": Event(key: "Delete", code: "Delete", keyCode: 46),
        "space": Event(key: " ", code: "Space", keyCode: 32),
        "arrowup": Event(key: "ArrowUp", code: "ArrowUp", keyCode: 38),
        "arrowdown": Event(key: "ArrowDown", code: "ArrowDown", keyCode: 40),
        "arrowleft": Event(key: "ArrowLeft", code: "ArrowLeft", keyCode: 37),
        "arrowright": Event(key: "ArrowRight", code: "ArrowRight", keyCode: 39),
        "home": Event(key: "Home", code: "Home", keyCode: 36),
        "end": Event(key: "End", code: "End", keyCode: 35),
        "pageup": Event(key: "PageUp", code: "PageUp", keyCode: 33),
        "pagedown": Event(key: "PageDown", code: "PageDown", keyCode: 34),
    ]

    private static let aliases: [String: String] = [
        "return": "enter", "esc": "escape", "up": "arrowup", "down": "arrowdown", "left": "arrowleft", "right": "arrowright", " ": "space",
    ]

    /// The names `browser_press` takes, as its description lists them.
    package static let names = ["Enter", "Escape", "Tab", "Backspace", "Delete", "Space", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Home", "End", "PageUp", "PageDown"]

    /// A key by its name (any case, a few aliases), or one character.
    package static func event(for key: String) -> Event? {
        if key.count == 1, key != " ", let scalar = key.unicodeScalars.first, !CharacterSet.controlCharacters.contains(scalar) {
            let upper = key.uppercased()
            let isLetter = upper.count == 1 && upper.unicodeScalars.allSatisfy { ("A"..."Z").contains($0) }
            let isDigit = key.unicodeScalars.allSatisfy { ("0"..."9").contains($0) }
            let code = isLetter ? "Key\(upper)" : isDigit ? "Digit\(key)" : ""
            let keyCode = isLetter || isDigit ? Int(upper.unicodeScalars.first?.value ?? 0) : 0
            return Event(key: key, code: code, keyCode: keyCode)
        }
        let lowered = key.lowercased()
        return named[aliases[lowered] ?? lowered]
    }

    package static func unknown(_ key: String) -> String {
        "No key “\(key)” — browser_press takes \(names.joined(separator: ", ")), or one character."
    }
}
