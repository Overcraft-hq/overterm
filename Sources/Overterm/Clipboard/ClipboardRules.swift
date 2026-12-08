import AppKit
import Foundation

/// What a clipboard item is, by what was copied — Signalbox's kinds: a
/// link, a colour, a file's name, an image, or text. Pure.
package enum ClipKind: String, Sendable, CaseIterable {
    case text, link, color, file, image

    /// A copied string's kind: a file when the pasteboard holds a file URL
    /// too (Finder's copy), a link by its scheme, a colour by its form.
    package static func detect(_ text: String, isFileURL: Bool) -> ClipKind {
        if isFileURL { return .file }
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        let lower = trimmed.lowercased()
        if !trimmed.contains(where: \.isWhitespace), lower.hasPrefix("http://") || lower.hasPrefix("https://") || lower.hasPrefix("mailto:") {
            return .link
        }
        if isColorString(trimmed) { return .color }
        return .text
    }

    /// `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb(…)` or `rgba(…)`.
    package static func isColorString(_ text: String) -> Bool {
        let value = text.trimmingCharacters(in: .whitespaces).lowercased()
        if value.range(of: "^#([0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$", options: .regularExpression) != nil { return true }
        return value.range(of: #"^rgba?\([0-9]{1,3},\s*[0-9]{1,3},\s*[0-9]{1,3}(,\s*[0-9.]+)?\)$"#, options: .regularExpression) != nil
    }

    /// A colour string's components, 0…1 (red, green, blue, alpha); nil
    /// for anything `isColorString` refuses.
    package static func components(_ text: String) -> (red: Double, green: Double, blue: Double, alpha: Double)? {
        let value = text.trimmingCharacters(in: .whitespaces).lowercased()
        guard isColorString(value) else { return nil }
        if value.hasPrefix("#") {
            let hex = Array(value.dropFirst())
            func part(_ start: Int, _ length: Int) -> Double? {
                guard hex.count >= start + length else { return nil }
                let digits = String(hex[start..<start + length])
                return UInt8(length == 1 ? digits + digits : digits, radix: 16).map { Double($0) / 255 }
            }
            let short = hex.count == 3
            let size = short ? 1 : 2
            guard let red = part(0, size), let green = part(size, size), let blue = part(2 * size, size) else { return nil }
            return (red, green, blue, hex.count == 8 ? part(6, 2) ?? 1 : 1)
        }
        let numbers = value.drop { $0 != "(" }.dropFirst().prefix { $0 != ")" }.split(separator: ",").map { Double($0.trimmingCharacters(in: .whitespaces)) }
        guard numbers.count >= 3, let red = numbers[0], let green = numbers[1], let blue = numbers[2] else { return nil }
        return (min(red, 255) / 255, min(green, 255) / 255, min(blue, 255) / 255, numbers.count > 3 ? min(numbers[3] ?? 1, 1) : 1)
    }

    package var symbol: String {
        switch self {
        case .text: "text.alignleft"
        case .link: "link"
        case .color: "paintpalette"
        case .file: "doc"
        case .image: "photo"
        }
    }

    package var label: String {
        switch self {
        case .text: "Text"
        case .link: "Link"
        case .color: "Colour"
        case .file: "File"
        case .image: "Image"
        }
    }
}

/// What the history keeps and how — Settings ▸ Clipboard, read in one
/// place. A value: the capture reads it off the main thread.
package struct ClipboardOptions: Equatable, Sendable {
    /// ⌥Space, Signalbox's key: Raycast and Alfred's too, so a clash is
    /// looked for (`ClipboardHotKeys`).
    package static let defaultHotKey = "alt+space"
    /// Password managers and the Mac's own keychain: never recorded, even
    /// when their copy carries no concealed mark.
    package static let defaultExcludedApps = [
        "com.1password.1password", "com.agilebits.onepassword7", "com.agilebits.onepassword-osx", "com.bitwarden.desktop", "com.apple.Passwords",
        "com.apple.keychainaccess", "org.keepassxc.keepassxc", "com.lastpass.LastPass", "com.dashlane.Dashlane", "in.sinew.Enpass-Desktop",
        "com.proton.pass.mac",
    ]
    /// Keys every app needs — editing's, quitting, closing, hiding, switching
    /// apps, Spotlight —, refused as the history's: taken system-wide, they
    /// would stop working everywhere.
    package static let refusedHotKeys: Set<String> = [
        "cmd+c", "cmd+v", "cmd+x", "cmd+z", "cmd+a", "cmd+q", "cmd+w", "cmd+tab", "cmd+space", "cmd+h", "cmd+m",
    ]

    package static func refusesHotKey(_ combo: KeyCombo) -> Bool { refusedHotKeys.contains(combo.text) }

    /// The most text one item keeps: a copy of a whole log is not history.
    package static let maxTextBytes = 1_000_000

    package var enabled = false
    package var hotKey: KeyCombo? = KeyCombo(defaultHotKey)
    package var maxItems = 500
    package var retentionDays = 0
    package var maxImageBytes = 2_000_000
    package var recordSecrets = false
    package var excludedApps: Set<String> = Set(defaultExcludedApps)

    package init() {}

    /// As settings.json has them, held security settings as they are in effect.
    @MainActor package init(settings: Settings) {
        enabled = settings.bool("clipboard.history")
        hotKey = KeyCombo(settings.string("clipboard.hotkey"))
        maxItems = Int(settings.number("clipboard.maxItems") ?? 500)
        retentionDays = Int(settings.number("clipboard.retentionDays") ?? 0)
        maxImageBytes = Int(settings.number("clipboard.maxImageMB") ?? 2) * 1_000_000
        recordSecrets = settings.bool("clipboard.recordSecrets")
        excludedApps = Set((settings.value("clipboard.excludedApps")?.list ?? []).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty })
    }
}

/// What a copy was: the pasteboard's types, its text or image, and the app
/// in front when it was made. Read off the main thread.
package struct ClipboardSnapshot: Sendable, Equatable {
    package var types: Set<String>
    package var text: String?
    /// PNG, or TIFF until `ClipboardReader.converted` makes it PNG.
    package var image: Data?
    package var imageIsTIFF = false
    /// The front app's bundle identifier, "" when unknown.
    package var app: String
    package var appName: String

    package init(types: Set<String>, text: String? = nil, image: Data? = nil, app: String = "", appName: String = "") {
        self.types = types
        self.text = text
        self.image = image
        self.app = app
        self.appName = appName
    }

    package var isFileURL: Bool { types.contains("public.file-url") }
}

/// Whether a copy is kept, and how. Pure: Signalbox's rules, then
/// Overterm's — its own secrets never, whatever the settings.
package enum ClipboardCapture: Equatable, Sendable {
    /// `secret`: kept only because `recordSecrets` is on — marked and masked.
    case text(String, kind: ClipKind, secret: Bool)
    case image(Data, secret: Bool)
    /// Not kept; `note` says why where saying so helps ("too large").
    case skip(note: String?)

    package static let secretNote = "Not kept: it looks like a password or a token. Settings ▸ Clipboard can keep such copies."

    package static func decide(_ copy: ClipboardSnapshot, options: ClipboardOptions) -> ClipboardCapture {
        // Overterm's own secrets — a Kubernetes Secret's value, a pane that
        // printed Terraform's — are never kept.
        if copy.types.contains(PasteboardMarks.overtermSecret) { return .skip(note: nil) }
        if !copy.app.isEmpty, options.excludedApps.contains(copy.app) { return .skip(note: nil) }
        let marked = PasteboardMarks.isPrivate(copy.types)
        if marked && !options.recordSecrets { return .skip(note: nil) }
        if let text = copy.text, !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            if text.utf8.count > ClipboardOptions.maxTextBytes {
                return .skip(note: "Not kept: \(ClipboardFormat.bytes(text.utf8.count)) of text is more than an item keeps (\(ClipboardFormat.bytes(ClipboardOptions.maxTextBytes))).")
            }
            let secret = marked || ClipboardPrivacy.looksLikeSecret(text)
            if secret && !options.recordSecrets { return .skip(note: secretNote) }
            return .text(text, kind: ClipKind.detect(text, isFileURL: copy.isFileURL), secret: secret)
        }
        if let image = copy.image {
            guard image.count <= options.maxImageBytes else {
                return .skip(
                    note: "Image not kept: \(ClipboardFormat.bytes(image.count)) is more than the \(ClipboardFormat.bytes(options.maxImageBytes)) Settings ▸ Clipboard allows.")
            }
            return .image(image, secret: marked)
        }
        return .skip(note: nil)
    }
}

/// What looks like a credential in copied text. Over-matching costs one
/// copy not kept; under-matching writes a live token to disk, so it errs
/// toward skipping. Signalbox's rules (`signalbox`), then Overterm's own
/// (`Secrets`): every token shape it hides elsewhere, what its credential
/// scrubber masks (but a bare `name=value`, which code is full of), and a
/// key copied on its own.
package enum ClipboardPrivacy {
    /// Signalbox's `looksLikeSecret` patterns, as it has them.
    package static let signalbox: [String] = [
        "gh[pousr]_[A-Za-z0-9]{16,}",
        "github_pat_[A-Za-z0-9_]{20,}",
        "sk-(ant-)?[A-Za-z0-9_-]{16,}",
        "xox[baprs]-[A-Za-z0-9-]{10,}",
        "AKIA[0-9A-Z]{16}",
        "ASIA[0-9A-Z]{16}",
        "AIza[0-9A-Za-z_-]{35}",
        #"eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}"#,
        #"(?i)\bbearer\s+[A-Za-z0-9._-]{20,}"#,
        // A key-ish name = a long opaque value; 12 characters keep
        // `let token = try decoder…` out.
        #"(?i)(api[_-]?key|secret|token|password|passwd)[a-z0-9_-]*["' ]*[=:]["' ]*[A-Za-z0-9/+_.-]{12,}"#,
    ]

    /// Past this, only a private key block is looked for: a whole file
    /// isn't a credential, and the scrubber's blobs would find one in any
    /// long text.
    package static let longText = 4_000

    package static func looksLikeSecret(_ text: String) -> Bool {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.contains("-----BEGIN") && trimmed.contains("PRIVATE KEY") { return true }
        // A token's shape is looked for in longer text too: a log line with a key in it.
        if trimmed.utf8.count <= 200_000, Secrets.maskTokens(in: trimmed).count > 0 { return true }
        guard trimmed.count <= longText else { return false }
        if signalbox.contains(where: { trimmed.range(of: $0, options: .regularExpression) != nil }) { return true }
        // The scrubber's credentials but its bare `name=value` — which
        // reads `let token = try …` as one: a PEM body, bearer and basic
        // auth, JWTs, AWS keys, vendors' prefixes, a quoted password.
        if credentialRegexes.contains(where: { $0.firstMatch(in: trimmed, range: NSRange(location: 0, length: (trimmed as NSString).length)) != nil }) {
            return true
        }
        // A key copied alone: one word of base64 with upper- and lowercase
        // letters and digits, as a key's random part has.
        return !trimmed.contains(where: \.isWhitespace) && trimmed.utf8.count <= 512 && Secrets.looksLikeBlob(trimmed)
    }

    /// `Secrets.credentialPatterns` without its last, bare `name=value` one.
    private static let credentialRegexes: [NSRegularExpression] = Secrets.credentialPatterns.dropLast().compactMap {
        try? NSRegularExpression(pattern: $0.0)
    }
}

/// Sizes and ages as the history says them.
package enum ClipboardFormat {
    package static func bytes(_ count: Int) -> String {
        ByteCountFormatter.string(fromByteCount: Int64(count), countStyle: .file)
    }

    /// One line of an item's text for its row.
    package static func line(_ text: String, limit: Int = 200) -> String {
        String(text.trimmingCharacters(in: .whitespacesAndNewlines).prefix(limit)).replacingOccurrences(of: "\n", with: " ")
            .replacingOccurrences(of: "\t", with: " ")
    }

    /// What a secret item shows until it is revealed.
    package static let hidden = "••••••••"
}
