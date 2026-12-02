import Foundation

/// What VoiceOver says of a resource list's row (A11Y-G3): a page's words
/// for it, in order, the empty ones left out, joined by commas — and, as
/// the table sets it, every word through the secrets filter. Pure.
package enum ResourceRowLabel {
    /// `words` joined: nil and blank ones left out, each trimmed.
    package static func said(_ words: [String?]) -> String {
        words.compactMap { $0?.trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty }.joined(separator: ", ")
    }

    /// A label as the table sets it: credentials (`password=…`, a token, a
    /// key's blob) and a URL's password masked, whatever the page put in —
    /// a cell's text is the cluster's or the engine's, never checked.
    package static func masked(_ label: String) -> String {
        Secrets.maskURLs(in: Secrets.scrubCredentials(label))
    }

    /// `1/3` (a Ready cell) said as `1 of 3 ready`; nil for anything else.
    package static func ready(_ text: String?) -> String? {
        guard let text else { return nil }
        let parts = text.split(separator: "/").map { $0.trimmingCharacters(in: .whitespaces) }
        guard parts.count == 2, let ready = Int(parts[0]), let of = Int(parts[1]) else { return nil }
        return "\(ready) of \(of) ready"
    }
}
