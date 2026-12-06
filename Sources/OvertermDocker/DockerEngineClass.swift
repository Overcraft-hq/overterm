import Foundation

/// Whether the engine Overterm reaches is production (D-3 (b), DOCK-G1):
/// suggested from its context's name or its remote host's, and raised by
/// hand — never lowered — through `docker.productionEngines`, a context's
/// name or a host. Kubernetes' rule for a context's name
/// (`KubeContextClass.productionPattern`). Nothing is locked: production's
/// remove, down, Clean Up and exec are asked with the engine's name typed,
/// its stop, restart, pause and kill asked plainly. Pure.
package enum DockerEngineClass {
    /// `prod`, `prd`, `production` or `live` as a word, split by `-`, `_`,
    /// `/`, `.`, `:` or `@`: `acme-prod` and `docker.prod.example.com`
    /// match, `product` and `delivery` don't.
    package static let productionPattern = #"(^|[-_/.:@])(prod|prd|production|live)([-_/.:@]|$)"#
    private static let production = try! NSRegularExpression(pattern: productionPattern, options: [.caseInsensitive])

    package static func isProductionName(_ name: String) -> Bool {
        production.firstMatch(in: name, range: NSRange(name.startIndex..., in: name)) != nil
    }

    /// What the engine is called where its name is typed: its context,
    /// else its remote host, else its address as `DOCKER_HOST` spells it.
    package static func name(of endpoint: DockerEndpoint) -> String {
        if let context = endpoint.context, !context.isEmpty, context != "default" { return context }
        return endpoint.remoteHost ?? endpoint.host
    }

    /// Whether `endpoint` is production: its context's or its remote
    /// host's name says so, or `raised` names its context, its host or its
    /// address (`docker.productionEngines`).
    package static func isProduction(_ endpoint: DockerEndpoint, raised: [String]) -> Bool {
        let names = [endpoint.context, endpoint.remoteHost].compactMap { $0 }.filter { !$0.isEmpty }
        if names.contains(where: isProductionName) { return true }
        return raised.contains { entry in
            let entry = entry.trimmingCharacters(in: .whitespaces)
            guard !entry.isEmpty else { return false }
            return entry == endpoint.host || names.contains { $0.caseInsensitiveCompare(entry) == .orderedSame }
        }
    }
}

extension DockerModel {
    /// Whether the engine it reaches is production (`DockerEngineClass`).
    package var isProduction: Bool { DockerEngineClass.isProduction(endpoint) }
    /// The engine's name, as a production question has it typed.
    package var engineName: String { endpoint.map(DockerEngineClass.name(of:)) ?? runtime.name }
    /// What a question says it reaches, production's mark first.
    package var confirmationScope: String? {
        endpoint.map { DockerEngineClass.scope($0, runtime: runtime, production: isProduction) }
    }
}

extension DockerEngineClass {

    /// What a question says it reaches (CON-U3): production's mark first.
    package static func scope(_ endpoint: DockerEndpoint, runtime: DockerRuntime, production: Bool) -> String {
        (production ? WriteConfirmation.productionMark : "") + endpoint.confirmationScope(runtime: runtime)
    }

    /// The verbs that interrupt what runs: asked plainly on production.
    package static func asksPlainly(_ action: DockerEngine.ContainerAction) -> Bool {
        switch action {
        case .stop, .restart, .pause, .kill: true
        case .start, .unpause: false
        }
    }

    /// The plain question for `action` on `count` containers of a
    /// production engine.
    package static func plainQuestion(_ action: DockerEngine.ContainerAction, names: [String], engine: String) -> (title: String, detail: String, button: String) {
        let verb = action.rawValue.capitalized
        let what = names.count == 1 ? "“\(names[0])”" : "\(names.count) containers"
        return ("\(verb) \(what) on \(engine)?", "\(engine) is a production engine.", verb)
    }

    /// Whether what was typed is the engine's name: spaces around it
    /// aside, as every typed-name sheet reads it.
    package static func typedMatches(_ typed: String?, name: String) -> Bool {
        typed?.trimmingCharacters(in: .whitespacesAndNewlines) == name
    }

    /// The setting's answer to `isProduction` for the engine Overterm
    /// reaches now; false with none.
    @MainActor package static func isProduction(_ endpoint: DockerEndpoint?) -> Bool {
        endpoint.map { isProduction($0, raised: Settings.shared.dockerProductionEngines) } ?? false
    }

    /// What an agent reads when its write on a remote engine is refused.
    package static func remoteRefusal(host: String) -> String {
        "The engine is remote, on \(host): agents only read it. The user can let agents ask to change a remote engine in Settings ▸ Docker."
    }
}
