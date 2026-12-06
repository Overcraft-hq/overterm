import Foundation

/// Whether a name looks like production: the one rule every target that
/// can be production suggests it by — a Terraform root (its default
/// pattern), a database connection, a remote Docker engine, an API
/// environment. A suggestion, never a lock: what it says is shown and
/// asked about (decision D-3, option b), and a class set by hand only
/// raises it. Pure.
///
/// Kubernetes keeps its own pattern (`KubeClassifier.productionPattern`,
/// the same words without the digit run) so no context's class moves.
package enum ProductionNames {
    /// `prod`, `prd`, `production` or `live` as a word of the name, a digit
    /// run allowed after it, split on `-`, `_`, `/`, `.`, `:` or `@` — so
    /// `orders-prod`, `prod1.db.internal`, `api@live` and EKS's ARNs match,
    /// and `product-api`, `delivery` or `reproduce` don't.
    package static let pattern = #"(^|[-_/.:@])(prod|prd|production|live)\d*([-_/.:@]|$)"#

    private static let regex = try! NSRegularExpression(pattern: pattern, options: [.caseInsensitive])

    /// True when `name` reads as production by the default pattern.
    package static func matches(_ name: String) -> Bool {
        !name.isEmpty && regex.firstMatch(in: name, range: NSRange(name.startIndex..., in: name)) != nil
    }

    /// The first of `names` that reads as production, said as its label and
    /// value ("host orders-prod.internal"); nil when none does. Empty
    /// values are skipped.
    package static func signal(_ names: [(label: String, value: String)]) -> String? {
        for (label, value) in names {
            let trimmed = value.trimmingCharacters(in: .whitespaces)
            if matches(trimmed) { return "\(label) \(trimmed)" }
        }
        return nil
    }
}
