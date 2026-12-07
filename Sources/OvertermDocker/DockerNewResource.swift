import Foundation

/// A new volume's or network's name, checked before the engine is asked
/// (DOCK-G5): as Docker reads one — a letter or digit, then letters,
/// digits, `_`, `.` or `-` — and not one there is already (the engine
/// would hand an existing volume back as if it were new). Pure.
package enum DockerNewResource {
    package static let pattern = #"^[a-zA-Z0-9][a-zA-Z0-9_.-]+$"#

    /// Why `name` can't be made, nil when it can.
    package static func refusal(_ name: String, kind: String, taken: [String]) -> String? {
        let name = name.trimmingCharacters(in: .whitespaces)
        guard name.range(of: pattern, options: .regularExpression) != nil else {
            return "“\(name)” isn't a \(kind) name Docker takes: a letter or digit, then letters, digits, _, . or -."
        }
        if taken.contains(name) { return "A \(kind) called “\(name)” is there already." }
        return nil
    }
}
