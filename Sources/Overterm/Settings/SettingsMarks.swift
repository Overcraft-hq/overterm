import Foundation

/// The settings that mark what is production, and whether each was
/// understood. One that wasn't — a pattern that is none, a class with a
/// letter too few, an account of eleven digits — counts for nothing in the
/// values, so it is looked for here: what guards agents takes it as "not
/// read", never as "nothing marked" (`Settings.marksNotRead`). Pure.
package enum SettingsMarks {
    package static let pattern = "terraform.productionPattern"
    package static let accounts = "terraform.productionAccounts"
    package static let roots = "terraform.roots"
    package static let contexts = "kubernetes.contexts"
    package static let keys = [pattern, accounts, roots, contexts]

    /// Of an entry's fields, those that say something of production.
    private static let fields: Set<String> = ["class", "writable"]

    /// Why the file's own value of a mark (as parsed; nil: not set) can't
    /// be understood, in words; nil when it can, and for any other key.
    package static func fault(_ key: String, _ raw: Any?) -> String? {
        guard keys.contains(key), let raw, let spec = SettingsSchema.byKey[key] else { return nil }
        guard let value = SettingValue(json: raw) else { return "“\(key)” has a value Overterm can't use" }
        if let problem = spec.problem(with: value) { return "“\(key)” \(problem)" }
        if key == accounts {
            let odd = value.list?.first { !$0.allSatisfy(\.isWhitespace) && !isAccount($0) }
            return odd.map { "“\(key)”: \(quoted($0)) isn't an AWS account's twelve digits" }
        }
        guard case .entries(let kind) = spec.kind, let entries = raw as? [String: [String: Any]] else { return nil }
        for (name, entry) in entries.sorted(by: { $0.key < $1.key }) {
            for (field, raw) in entry.sorted(by: { $0.key < $1.key }) {
                let place = "“\(key)” › \(quoted(name)): \(quoted(field))"
                // A name nobody knows may be one of the two with a slip in it.
                guard let known = kind.fields.first(where: { $0.name == field }) else { return "\(place) isn't a field Overterm knows" }
                guard fields.contains(field) else { continue }
                let probe = SettingSpec(key: key, section: spec.section, group: spec.group, title: spec.title, kind: known.kind, defaultValue: nil)
                guard let value = SettingValue(json: raw) else { return "\(place) has a value Overterm can't use" }
                if let problem = probe.problem(with: value) { return "\(place) \(problem)" }
            }
        }
        return nil
    }

    /// An account's twelve digits, however they are written down
    /// (`1234-5678-9012`).
    package static func isAccount(_ text: String) -> Bool {
        let digits = text.filter { $0 != "-" && !$0.isWhitespace }
        return digits.count == 12 && digits.allSatisfy { $0.isASCII && $0.isNumber }
    }

    /// What follows from a mark not read, after its words.
    package static let consequence =
        "Until it is mended Overterm can't tell what is production, and holds agents back as if everything were."

    private static func quoted(_ text: String) -> String { VisibleText.displayed(SettingsJSON.canonical(text) ?? text) }
}
