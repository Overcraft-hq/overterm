import AppKit

/// The saved passwords this run filled or saved, kept in memory only so
/// that no agent's tool ever says one: every tool's answer, and the briefs
/// an agent is handed, have them replaced by `[password]` — as typed, as
/// JSON escapes them, and as a form body encodes them. Never on disk.
package final class BrowserLoginSecretsSeen: @unchecked Sendable {
    package static let shared = BrowserLoginSecretsSeen()
    private let lock = NSLock()
    private var values: Set<String> = []

    package init() {}

    /// A password filled or saved: too short to scrub safely (under four
    /// characters) is passed over.
    package func note(_ password: String) {
        guard password.count >= 4 else { return }
        lock.withLock { _ = values.insert(password) }
    }

    package var isEmpty: Bool { lock.withLock { values.isEmpty } }

    package func scrub(_ text: String) -> String {
        let known = lock.withLock { values }
        return known.isEmpty ? text : BrowserLoginScrub.scrub(text, secrets: known)
    }

    /// Every string inside a tool's JSON answer, scrubbed.
    package func scrub(json value: Any) -> Any {
        if isEmpty { return value }
        switch value {
        case let text as String: return scrub(text)
        case let list as [Any]: return list.map { scrub(json: $0) }
        case let object as [String: Any]: return object.mapValues { scrub(json: $0) }
        default: return value
        }
    }
}

/// Pure: a secret's spellings out of a text.
package enum BrowserLoginScrub {
    package static let mark = "[password]"

    /// What `secret` may look like in an answer: itself, JSON-escaped, and
    /// percent-encoded as a form or a query sends it.
    package static func spellings(_ secret: String) -> [String] {
        var out = [secret]
        if let data = try? JSONEncoder().encode(secret), let json = String(data: data, encoding: .utf8) {
            out.append(String(json.dropFirst().dropLast()))
        }
        var form = CharacterSet.alphanumerics
        form.insert(charactersIn: "-._*")
        if let encoded = secret.addingPercentEncoding(withAllowedCharacters: form) {
            out.append(encoded)
            out.append(encoded.replacingOccurrences(of: "%20", with: "+"))
        }
        if let query = secret.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed) { out.append(query) }
        return Array(Set(out))
    }

    package static func scrub(_ text: String, secrets: Set<String>) -> String {
        let all = secrets.flatMap(spellings).filter { $0.count >= 4 }.sorted { $0.count > $1.count }
        var out = text
        for spelling in all where out.contains(spelling) { out = out.replacingOccurrences(of: spelling, with: mark) }
        return out
    }
}

/// A saved password copied from Settings: with the concealed marks, and
/// cleared after `clearAfter` unless something else was copied since.
@MainActor
package enum BrowserLoginClipboard {
    package static let clearAfter: TimeInterval = 90

    /// Pure: the copy is still ours to clear.
    package nonisolated static func shouldClear(copiedAt count: Int, now: Int) -> Bool { count == now }

    package static func copy(_ password: String, to pasteboard: NSPasteboard = .general, after delay: TimeInterval = clearAfter) {
        PasteboardMarks.writeSecret(password, to: pasteboard)
        let count = pasteboard.changeCount
        DispatchQueue.main.asyncAfter(deadline: .now() + delay) {
            MainActor.assumeIsolated {
                if shouldClear(copiedAt: count, now: pasteboard.changeCount) { pasteboard.clearContents() }
            }
        }
    }
}
