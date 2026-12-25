import Foundation

@testable import Overterm
@testable import OvertermCore
@testable import OvertermKubernetes

/// The fixtures' contexts a person marked production in
/// `kubernetes.contexts`: nothing is production by its name, so a test
/// about production says which context is.
enum KubeTestMarks {
    static let production: Set<String> = ["fake-prod", "acme-prod"]

    /// The class a fixture's context has: `set` by hand, else its mark.
    static func kind(_ name: String, set: KubeContextClass? = nil) -> KubeContextClass {
        KubeClassifier.classify(context: name, set: set ?? (production.contains(name) ? .production : nil))
    }

    /// The marks as `kubernetes.contexts` holds them.
    static let settings: [String: KubeContextSettings] = Dictionary(
        uniqueKeysWithValues: production.map { ($0, KubeContextSettings(contextClass: .production)) })
}
