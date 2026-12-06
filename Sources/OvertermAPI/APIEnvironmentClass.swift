import Foundation

/// Whether an API environment is production (D-3 (b), API-G1): suggested
/// from its name, or from a host one of its values names, and raised by
/// hand — never lowered — through `api.productionEnvironments`. The class
/// is Overterm's, in settings.json: nothing of it is written into the
/// collection, whose files stay Bruno's. Pure.
package enum APIEnvironmentClass {
    /// `prod`, `prd`, `production` or `live` as a word, split by `-`, `_`,
    /// `/`, `.`, `:`, `@` or a space — Kubernetes' rule for a context's name
    /// (`KubeClassifier.productionPattern`), with the space environments'
    /// names have: `Prod EU` and `api.prod.example.com` match, `product`
    /// and `delivery` don't.
    package static let productionPattern = #"(^|[-_/.:@ ])(prod|prd|production|live)([-_/.:@ ]|$)"#
    private static let production = try! NSRegularExpression(pattern: productionPattern, options: [.caseInsensitive])

    package static func isProductionName(_ name: String) -> Bool {
        production.firstMatch(in: name, range: NSRange(name.startIndex..., in: name)) != nil
    }

    /// The first host among `values` (the environment's own variables,
    /// secrets left out) that reads as production, by name.
    package static func productionHost(in values: [String: String]) -> String? {
        for name in values.keys.sorted() {
            guard let value = values[name], value.contains("://"), let host = URL(string: value.trimmingCharacters(in: .whitespaces))?.host,
                isProductionName(host)
            else { continue }
            return host
        }
        return nil
    }

    /// Whether `environment` of `collection` is production: by its name, a
    /// host its values name, or an entry of `raised` — the environment's
    /// name, or `Collection/Environment` for one collection's only.
    package static func isProduction(environment: String, collection: String, values: [String: String], raised: [String]) -> Bool {
        if isProductionName(environment) || productionHost(in: values) != nil { return true }
        return raised.contains { entry in
            let entry = entry.trimmingCharacters(in: .whitespaces)
            return entry.caseInsensitiveCompare(environment) == .orderedSame
                || entry.caseInsensitiveCompare(collection + "/" + environment) == .orderedSame
        }
    }

    /// What an agent sends without being asked, outside production.
    package static let safeMethods: Set<String> = ["GET", "HEAD", "OPTIONS"]

    package static func isSafe(_ method: String) -> Bool { safeMethods.contains(method.uppercased()) }
}

/// What an agent's API call needs before it is sent (API-G1). Pure.
package enum APIAgentGate {
    package enum Decision: Equatable {
        /// Sent as asked: a read outside production.
        case free
        /// Asked first, on the agent's tab's window or its Inbox card; on
        /// production with the environment's name typed.
        case ask
        /// Never sent: production while agents may not send there.
        case refuse
    }

    /// - Parameters:
    ///   - methods: every method the call would send (a run's: each request's).
    ///   - run: a folder or collection run — asked always.
    ///   - productionAllowed: `api.agentProduction`.
    package static func decide(methods: [String], production: Bool, run: Bool, productionAllowed: Bool) -> Decision {
        if production { return productionAllowed ? .ask : .refuse }
        if run || methods.contains(where: { !APIEnvironmentClass.isSafe($0) }) { return .ask }
        return .free
    }

    /// What the agent reads when production is refused.
    package static func refusal(environment: String) -> String {
        "“\(environment)” is a production environment: agents don't send requests there. The user can send it, or turn on Settings ▸ API Client ▸ Agents can send to production environments (each request is asked)."
    }

    /// What the agent reads when the person said no.
    package static let declined = "The user didn't allow it: nothing was sent."

    /// The scope line a confirmation shows: production's mark first.
    package static func scope(environment: String?, collection: String?, production: Bool) -> String {
        let parts = [environment ?? "No environment", collection].compactMap { $0 }.joined(separator: " · ")
        return production ? WriteConfirmation.productionMark + parts : parts
    }
}
