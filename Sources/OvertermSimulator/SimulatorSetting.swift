import Foundation

/// What Device ▸ changes on the device itself (BROW-N6), each one
/// documented `simctl` line on the shown device — checked against
/// `xcrun simctl help ui|status_bar|push|location|privacy|shutdown|erase`
/// (Xcode 27.2). Pure: the arguments, the words, and what a person typed
/// checked before it becomes an argument. Nothing here runs anything.
package enum SimulatorSetting: Equatable, Sendable {
    case appearance(dark: Bool)
    case contentSize(ContentSize)
    case increaseContrast(Bool)
    /// The tidy set a screenshot wants: 9:41, full bars, a full battery.
    case statusBarOverride
    case statusBarClear
    /// A `.apns` payload's path; the bundle only where the file names none.
    case push(file: String, bundle: String?)
    case location(latitude: Double, longitude: Double)
    case locationClear
    case privacy(PrivacyAction, PrivacyService, bundle: String?)
    case shutdown
    case erase

    /// `simctl ui <device> content_size`'s categories, smallest first.
    package enum ContentSize: String, CaseIterable, Sendable {
        case extraSmall = "extra-small"
        case small
        case medium
        case large
        case extraLarge = "extra-large"
        case extraExtraLarge = "extra-extra-large"
        case extraExtraExtraLarge = "extra-extra-extra-large"
        case accessibilityMedium = "accessibility-medium"
        case accessibilityLarge = "accessibility-large"
        case accessibilityExtraLarge = "accessibility-extra-large"
        case accessibilityExtraExtraLarge = "accessibility-extra-extra-large"
        case accessibilityExtraExtraExtraLarge = "accessibility-extra-extra-extra-large"

        /// "Extra Large", "Accessibility Medium" — and iOS's default said.
        package var title: String {
            let words = rawValue.split(separator: "-").map { $0.prefix(1).uppercased() + $0.dropFirst() }.joined(separator: " ")
            return self == .large ? "\(words) (the default)" : words
        }
    }

    package enum PrivacyAction: String, CaseIterable, Sendable {
        case grant, revoke, reset

        package var title: String { rawValue.prefix(1).uppercased() + rawValue.dropFirst() }
        /// `grant` and `revoke` need an app; `reset` takes one or every app.
        package var needsBundle: Bool { self != .reset }
    }

    /// `simctl privacy`'s services, in its help's order.
    package enum PrivacyService: String, CaseIterable, Sendable {
        case all
        case calendar
        case contactsLimited = "contacts-limited"
        case contacts
        case location
        case locationAlways = "location-always"
        case photosAdd = "photos-add"
        case photos
        case mediaLibrary = "media-library"
        case microphone
        case motion
        case reminders
        case siri
    }

    /// The status bar Override sets, as `status_bar override`'s flags.
    package static let tidyStatusBar = [
        "--time", "9:41", "--dataNetwork", "wifi", "--wifiMode", "active", "--wifiBars", "3",
        "--cellularMode", "active", "--cellularBars", "4", "--batteryState", "charged", "--batteryLevel", "100",
    ]

    /// `simctl`'s arguments for it on `udid` — an argv, never a shell's line.
    package func arguments(_ udid: String) -> [String] {
        switch self {
        case .appearance(let dark): ["simctl", "ui", udid, "appearance", dark ? "dark" : "light"]
        case .contentSize(let size): ["simctl", "ui", udid, "content_size", size.rawValue]
        case .increaseContrast(let on): ["simctl", "ui", udid, "increase_contrast", on ? "enabled" : "disabled"]
        case .statusBarOverride: ["simctl", "status_bar", udid, "override"] + Self.tidyStatusBar
        case .statusBarClear: ["simctl", "status_bar", udid, "clear"]
        case .push(let file, let bundle): ["simctl", "push", udid] + (bundle.map { [$0] } ?? []) + [file]
        case .location(let latitude, let longitude):
            ["simctl", "location", udid, "set", "\(Self.degrees(latitude)),\(Self.degrees(longitude))"]
        case .locationClear: ["simctl", "location", udid, "clear"]
        case .privacy(let action, let service, let bundle):
            ["simctl", "privacy", udid, action.rawValue, service.rawValue] + (bundle.map { [$0] } ?? [])
        case .shutdown: ["simctl", "shutdown", udid]
        case .erase: ["simctl", "erase", udid]
        }
    }

    /// What the note line says once `simctl` did it, on the device named.
    package func done(on name: String) -> String {
        switch self {
        case .appearance(let dark): "\(name): \(dark ? "dark" : "light") appearance"
        case .contentSize(let size): "\(name): content size \(size.rawValue)"
        case .increaseContrast(let on): "\(name): Increase Contrast \(on ? "on" : "off")"
        case .statusBarOverride: "\(name): status bar overridden — 9:41, full bars, full battery"
        case .statusBarClear: "\(name): status bar overrides cleared"
        case .push(let file, _): "\(name): pushed \((file as NSString).lastPathComponent)"
        case .location(let latitude, let longitude): "\(name): location set to \(Self.degrees(latitude)), \(Self.degrees(longitude))"
        case .locationClear: "\(name): simulated location cleared"
        case .privacy(let action, let service, let bundle):
            "\(name): \(action.rawValue) \(service.rawValue) — \(bundle ?? "every app")"
        case .shutdown: "\(name) shut down"
        case .erase: "\(name) erased"
        }
    }

    /// What the note line says when `simctl` refused it, before its words.
    package var failure: String {
        switch self {
        case .appearance: "Couldn't change the appearance"
        case .contentSize: "Couldn't change the content size"
        case .increaseContrast: "Couldn't change Increase Contrast"
        case .statusBarOverride: "Couldn't override the status bar"
        case .statusBarClear: "Couldn't clear the status bar"
        case .push(let file, _): "Couldn't push \((file as NSString).lastPathComponent)"
        case .location: "Couldn't set the location"
        case .locationClear: "Couldn't clear the location"
        case .privacy(let action, let service, _): "Couldn't \(action.rawValue) \(service.rawValue)"
        case .shutdown: "Couldn't shut down"
        case .erase: "Couldn't erase"
        }
    }

    /// How long `simctl` gets before it is stopped.
    package var timeout: TimeInterval {
        switch self {
        case .erase: 120
        case .shutdown: 60
        default: 20
        }
    }

    /// Erase takes a device that is shut down — `simctl` refuses a booted
    /// one — and everything else one that is booted.
    package var needsBooted: Bool { self != .erase }

    /// The device list is worth reading again after it.
    package var changesDevices: Bool { self == .shutdown || self == .erase }

    /// One of `simctl ui`'s values changed: the menu's ticks are read again.
    package var changesUI: Bool {
        switch self {
        case .appearance, .contentSize, .increaseContrast: true
        default: false
        }
    }

    // MARK: What simctl reports

    /// The three values `simctl ui <device> <option>` prints with no argument.
    package enum Reading: String, CaseIterable, Sendable {
        case appearance
        case contentSize = "content_size"
        case increaseContrast = "increase_contrast"

        package func arguments(_ udid: String) -> [String] { ["simctl", "ui", udid, rawValue] }
    }

    /// What the menu ticks: each as `simctl` printed it, nil when unread —
    /// "unknown" and "unsupported" tick nothing either.
    package struct UIState: Equatable, Sendable {
        package var appearance: String?
        package var contentSize: String?
        package var increaseContrast: String?

        package init(appearance: String? = nil, contentSize: String? = nil, increaseContrast: String? = nil) {
            self.appearance = appearance
            self.contentSize = contentSize
            self.increaseContrast = increaseContrast
        }

        package var isDark: Bool? { appearance == "dark" ? true : appearance == "light" ? false : nil }
        package var size: ContentSize? { contentSize.flatMap(ContentSize.init(rawValue:)) }
        package var contrast: Bool? { increaseContrast == "enabled" ? true : increaseContrast == "disabled" ? false : nil }

        package mutating func set(_ reading: Reading, _ printed: String?) {
            let value = printed.flatMap(SimulatorSetting.value(printed:))
            switch reading {
            case .appearance: appearance = value
            case .contentSize: contentSize = value
            case .increaseContrast: increaseContrast = value
            }
        }
    }

    /// One word off `simctl ui`'s output: its first line, nil for none or
    /// for what isn't a single word.
    package static func value(printed: String) -> String? {
        let line = firstLine(printed)
        guard !line.isEmpty, !line.contains(" "), line.count <= 60 else { return nil }
        return line
    }

    // MARK: What a person typed

    /// The first line of what `simctl` wrote, short enough for the note.
    package static func firstLine(_ said: String) -> String {
        for line in said.split(whereSeparator: \.isNewline) {
            let text = line.trimmingCharacters(in: .whitespaces)
            guard !text.isEmpty else { continue }
            return text.count > 200 ? String(text.prefix(199)) + "…" : text
        }
        return ""
    }

    /// A bundle identifier as typed: letters, digits, `.`, `-` and `_`,
    /// beginning with a letter or digit — so never an option to `simctl`.
    package static func bundleIdentifier(_ typed: String) -> String? {
        let text = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let first = text.unicodeScalars.first, text.count <= 155 else { return nil }
        func plain(_ scalar: Unicode.Scalar) -> Bool {
            scalar.isASCII && (CharacterSet.alphanumerics.contains(scalar))
        }
        guard plain(first), text.unicodeScalars.allSatisfy({ plain($0) || $0 == "." || $0 == "-" || $0 == "_" }) else { return nil }
        return text
    }

    /// "41.0082, 28.9784" (a comma, a space or both between them; `.` the
    /// decimal separator, as `simctl` asks): a latitude within ±90 and a
    /// longitude within ±180, else nil.
    package static func coordinate(_ typed: String) -> (latitude: Double, longitude: Double)? {
        let parts = typed.split(whereSeparator: { $0 == "," || $0.isWhitespace }).map(String.init)
        guard parts.count == 2, let latitude = number(parts[0]), let longitude = number(parts[1]),
            (-90...90).contains(latitude), (-180...180).contains(longitude)
        else { return nil }
        return (latitude, longitude)
    }

    /// Digits with a sign and one `.` — not `1e3`, `nan`, `0x10` or
    /// `infinity`, which `Double` would read.
    private static func number(_ text: String) -> Double? {
        var digits = text[...]
        if digits.hasPrefix("-") || digits.hasPrefix("+") { digits = digits.dropFirst() }
        guard !digits.isEmpty, digits.count <= 20, digits.allSatisfy({ $0.isASCII && ($0.isNumber || $0 == ".") }),
            digits.filter({ $0 == "." }).count <= 1, digits != "."
        else { return nil }
        return Double(text)
    }

    /// A coordinate as `simctl location set` reads it: `.` whatever the
    /// Mac's locale, six places at most, no exponent.
    package static func degrees(_ value: Double) -> String {
        var text = String(format: "%.6f", locale: Locale(identifier: "en_US_POSIX"), value)
        while text.hasSuffix("0") { text.removeLast() }
        if text.hasSuffix(".") { text.removeLast() }
        return text == "-0" ? "0" : text
    }
}

/// A `.apns` file read before it is pushed: `simctl push` takes a JSON
/// object with an `aps` key, 4096 bytes at most, and the app either from
/// its "Simulator Target Bundle" key or as an argument. Pure.
package enum SimulatorPush {
    /// `simctl push`'s limit on a payload.
    package static let maxBytes = 4096

    package enum Problem: Error, Equatable {
        case tooLarge(Int)
        case notAnObject
        case noAps

        package var said: String {
            switch self {
            case .tooLarge(let bytes): "is \(bytes) bytes — a push payload is \(SimulatorPush.maxBytes) at most"
            case .notAnObject: "isn't a JSON object"
            case .noAps: "has no \"aps\" key"
            }
        }
    }

    /// The payload's own target, nil when it names none — then the bundle
    /// identifier is asked.
    package static func targetBundle(of data: Data) -> Result<String?, Problem> {
        guard data.count <= maxBytes else { return .failure(.tooLarge(data.count)) }
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return .failure(.notAnObject) }
        guard object["aps"] != nil else { return .failure(.noAps) }
        let target = (object["Simulator Target Bundle"] as? String).flatMap(SimulatorSetting.bundleIdentifier)
        return .success(target)
    }

    /// The same for a file, read no further than a byte past the limit.
    package static func targetBundle(ofFile url: URL) -> Result<String?, Problem> {
        guard let handle = try? FileHandle(forReadingFrom: url) else { return .failure(.notAnObject) }
        defer { try? handle.close() }
        let data = (try? handle.read(upToCount: maxBytes + 1)) ?? Data()
        return targetBundle(of: data)
    }

    /// How far the search for a checkout's `.apns` files goes.
    package struct Limits: Equatable, Sendable {
        package var depth = 6
        package var entries = 20_000
        package var files = 50

        package init(depth: Int = 6, entries: Int = 20_000, files: Int = 50) {
            self.depth = depth
            self.entries = entries
            self.files = files
        }
    }

    /// Folders never worth a look: dependencies and build output.
    package static let skipped: Set<String> = ["node_modules", "Pods", "Carthage", "DerivedData", "build", "vendor", "dist", "target"]

    /// The checkout's `.apns` files, by path: downwards only, never through
    /// a link or a hidden folder, bounded in depth, entries and results —
    /// and nothing at all for `/`, the home folder or a folder above it,
    /// which are no checkout. Blocking: call it off the main thread.
    package static func files(in checkout: URL, home: URL = FileManager.default.homeDirectoryForCurrentUser, limits: Limits = Limits()) -> [URL] {
        let root = checkout.standardizedFileURL
        let homePath = home.standardizedFileURL.path
        guard root.pathComponents.count > 1, root.path != homePath, !homePath.hasPrefix(root.path.hasSuffix("/") ? root.path : root.path + "/") else { return [] }
        var found: [URL] = []
        var seen = 0
        var level = [root]
        let keys: [URLResourceKey] = [.isDirectoryKey, .isSymbolicLinkKey]
        for _ in 0...max(0, limits.depth) {
            var next: [URL] = []
            for folder in level {
                guard let entries = try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: keys, options: [.skipsHiddenFiles])
                else { continue }
                for entry in entries {
                    seen += 1
                    guard seen <= limits.entries else { return found.sorted { $0.path < $1.path } }
                    let values = try? entry.resourceValues(forKeys: Set(keys))
                    if values?.isSymbolicLink == true { continue }
                    if values?.isDirectory == true {
                        if !skipped.contains(entry.lastPathComponent) { next.append(entry) }
                    } else if entry.pathExtension.lowercased() == "apns" {
                        found.append(entry)
                        guard found.count < limits.files else { return found.sorted { $0.path < $1.path } }
                    }
                }
            }
            guard !next.isEmpty else { break }
            level = next
        }
        return found.sorted { $0.path < $1.path }
    }
}
