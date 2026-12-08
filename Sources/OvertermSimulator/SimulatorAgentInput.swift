import Foundation

/// What an agent hands the simulator's tools, checked before anything
/// reaches `simctl` or the device (BROW-N1). Pure.
package enum SimulatorAgentInput {
    /// A device's UDID as `simctl list` gives it: a UUID, nothing else —
    /// never an option, never `booted`.
    package static func isUDID(_ text: String) -> Bool {
        text.count == 36 && UUID(uuidString: text) != nil
    }

    /// A bundle identifier `simctl launch` and `terminate` may be handed:
    /// reverse-DNS, two parts at least, letters, digits, `-` and `_` —
    /// never one that reads as an option. Nil when it can't be one.
    package static func bundleID(_ text: String) -> String? {
        let id = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard (3...255).contains(id.count), !id.hasPrefix("-"), !id.hasPrefix("."), !id.hasSuffix(".") else { return nil }
        let parts = id.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count >= 2 else { return nil }
        let allowed = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_")
        for part in parts {
            guard !part.isEmpty, part.unicodeScalars.allSatisfy({ allowed.contains($0) }) else { return nil }
        }
        return id
    }

    /// Schemes an agent may not open on the device: the Mac's files, and
    /// script or data dressed as an address.
    package static let refusedSchemes: Set<String> = ["file", "javascript", "data", "vbscript", "about", "blob"]

    package enum URLCheck: Equatable {
        case open(String)
        case refused(String)
    }

    /// An address for `simctl openurl`: http(s), or an app's own scheme (a
    /// deep link, `myapp://orders/1`); a bare `localhost:3000` as http
    /// (`SimulatorControl.openableURL`). Never a file, a script or data.
    package static func url(_ text: String) -> URLCheck {
        let typed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !typed.isEmpty else { return .refused("sim_open_url needs “url”.") }
        guard typed.count <= 4096 else { return .refused("The address is longer than 4096 characters.") }
        guard !typed.hasPrefix("-") else { return .refused("“\(typed)” isn't an address.") }
        guard let openable = SimulatorControl.openableURL(typed), let url = URL(string: openable), let scheme = url.scheme?.lowercased()
        else { return .refused("“\(typed)” isn't an address: give a URL with its scheme (https://…, myapp://…).") }
        let first = scheme.unicodeScalars.first.map { CharacterSet.letters.contains($0) } ?? false
        let rest = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyz0123456789+-.")
        guard first, scheme.unicodeScalars.allSatisfy({ rest.contains($0) }) else { return .refused("“\(scheme)” isn't a URL scheme.") }
        guard !refusedSchemes.contains(scheme) else {
            return .refused("\(scheme): addresses aren't opened on the simulator for agents — http(s) or an app's own scheme only.")
        }
        return .open(openable)
    }

    /// A tap's place: a fraction of the screen's width and height, from
    /// its top left. Nil outside 0…1 or not a number.
    package static func ratio(_ value: Any?) -> Double? {
        let number: Double?
        switch value {
        case let value as Double: number = value
        case let value as Int: number = Double(value)
        case let value as NSNumber: number = value.doubleValue
        default: number = nil
        }
        guard let number, number.isFinite, (0...1).contains(number) else { return nil }
        return number
    }

    /// The longest text one `sim_type` types.
    package static let typeLimit = 500

    /// One key of a US keyboard, by AppKit's virtual key code (what
    /// `SimulatorInput.key` takes), shifted or not.
    package struct Stroke: Equatable, Sendable {
        package var code: UInt16
        package var shift: Bool

        package init(code: UInt16, shift: Bool = false) {
            self.code = code
            self.shift = shift
        }
    }

    /// Shift's own key code.
    package static let shiftCode: UInt16 = 56

    /// The keys that type `text` on a US layout — what the device's own
    /// keyboard reads, the hardware keyboard's. `.failure` names the first
    /// character none types (an emoji, an accent): the agent can open a
    /// URL or paste another way instead.
    package static func strokes(for text: String) -> Result<[Stroke], Refusal> {
        guard !text.isEmpty else { return .failure(Refusal("sim_type needs “text”.")) }
        guard text.count <= typeLimit else { return .failure(Refusal("sim_type types at most \(typeLimit) characters at a time.")) }
        var strokes: [Stroke] = []
        for character in text {
            guard let stroke = keys[character] else {
                return .failure(Refusal("“\(character)” has no key on the simulator's US keyboard: only ASCII letters, digits, punctuation, spaces, tabs and newlines are typed."))
            }
            strokes.append(stroke)
        }
        return .success(strokes)
    }

    package struct Refusal: Error, Equatable {
        package var message: String
        package init(_ message: String) { self.message = message }
    }

    /// `<HIToolbox/Events.h>`'s ANSI codes, and what Shift makes of them.
    private static let keys: [Character: Stroke] = {
        let plain: [(Character, UInt16)] = [
            ("a", 0), ("s", 1), ("d", 2), ("f", 3), ("h", 4), ("g", 5), ("z", 6), ("x", 7), ("c", 8), ("v", 9), ("b", 11), ("q", 12),
            ("w", 13), ("e", 14), ("r", 15), ("y", 16), ("t", 17), ("1", 18), ("2", 19), ("3", 20), ("4", 21), ("6", 22), ("5", 23),
            ("=", 24), ("9", 25), ("7", 26), ("-", 27), ("8", 28), ("0", 29), ("]", 30), ("o", 31), ("u", 32), ("[", 33), ("i", 34),
            ("p", 35), ("\n", 36), ("l", 37), ("j", 38), ("'", 39), ("k", 40), (";", 41), ("\\", 42), (",", 43), ("/", 44), ("n", 45),
            ("m", 46), (".", 47), ("\t", 48), (" ", 49), ("`", 50),
        ]
        let shifted: [(Character, Character)] = [
            ("!", "1"), ("@", "2"), ("#", "3"), ("$", "4"), ("%", "5"), ("^", "6"), ("&", "7"), ("*", "8"), ("(", "9"), (")", "0"),
            ("_", "-"), ("+", "="), ("{", "["), ("}", "]"), ("|", "\\"), (":", ";"), ("\"", "'"), ("<", ","), (">", "."), ("?", "/"),
            ("~", "`"),
        ]
        var keys: [Character: Stroke] = [:]
        for (character, code) in plain { keys[character] = Stroke(code: code) }
        keys["\r\n"] = Stroke(code: 36)
        for (character, base) in shifted { keys[character] = Stroke(code: keys[base]!.code, shift: true) }
        for letter in "abcdefghijklmnopqrstuvwxyz" {
            keys[Character(letter.uppercased())] = Stroke(code: keys[letter]!.code, shift: true)
        }
        return keys
    }()
}
