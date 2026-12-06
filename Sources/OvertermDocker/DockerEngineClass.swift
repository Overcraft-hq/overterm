import Foundation

/// What kind of engine Overterm talks to, and so what it asks before a
/// write there (DOCK-G1, decision D-3 (b): Kubernetes' model). Ordered:
/// a class set by hand only ever raises the one the engine's name and
/// address suggest.
package enum DockerEngineClass: String, CaseIterable, Comparable, Sendable {
    case local, remote, production

    package var title: String {
        switch self {
        case .production: "Production"
        case .remote: "Remote"
        case .local: "Local"
        }
    }

    private var rank: Int {
        switch self {
        case .local: 0
        case .remote: 1
        case .production: 2
        }
    }

    package static func < (a: DockerEngineClass, b: DockerEngineClass) -> Bool { a.rank < b.rank }
}

/// An engine's own settings: its entry in `docker.engines`, by its
/// context's name or its host.
package struct DockerEngineSettings: Equatable, Sendable {
    /// Set by hand; it only raises the suggested class (`local` on a
    /// production-named engine changes nothing). Nil: the name decides.
    package var engineClass: DockerEngineClass?
    /// Nil: writable, on every class. False: Overterm changes nothing on
    /// it — production included; nothing is ever locked otherwise.
    package var writable: Bool?
    /// Agents' writes on a remote or production engine: off unless true.
    /// A local engine follows `docker.agentWrites` alone.
    package var agentWrites: Bool?

    package init(engineClass: DockerEngineClass? = nil, writable: Bool? = nil, agentWrites: Bool? = nil) {
        self.engineClass = engineClass
        self.writable = writable
        self.agentWrites = agentWrites
    }

    package init(fields: [String: SettingValue]) {
        engineClass = fields["class"]?.string.flatMap(DockerEngineClass.init(rawValue:))
        writable = fields["writable"]?.bool
        agentWrites = fields["agentWrites"]?.bool
    }

    /// What an entry may hold, for SettingsSchema to check.
    package static let fields: [SettingField] = [
        SettingField(
            name: "class", kind: .choice(DockerEngineClass.allCases.map { SettingOption(value: $0.rawValue, label: $0.title) }),
            help: "production, remote or local; unset, the engine's name and host decide. Set by hand it only raises: local on a production name changes nothing."
        ),
        SettingField(
            name: "writable", kind: .toggle,
            help: "Whether Overterm may change anything on this engine; unset, it may, on every class. Off: read-only, production included."),
        SettingField(
            name: "agentWrites", kind: .toggle,
            help:
                "A remote or production engine only: On lets agents ask to change it (Agents can ask to change Docker on too), each asked naming the engine. Off by default there; a local engine follows that setting alone."
        ),
    ]

    /// Every engine's, from the setting's value.
    package static func all(from value: SettingValue?) -> [String: DockerEngineSettings] {
        (value?.entries ?? [:]).mapValues(DockerEngineSettings.init(fields:))
    }
}

/// Which class an engine is, by the rule Kubernetes and Terraform use for
/// their targets: production by a word of its name — its context's, or the
/// host it is reached at —, local when it is on this Mac (its own socket, a
/// VM's forwarded to localhost), else remote. Pure.
package enum DockerEngineClassifier {
    /// `prod`, `prd`, `production` or `live` as a word of the name
    /// (Terraform's default pattern: a digit run allowed, `prod2`).
    private static let production = try! NSRegularExpression(
        pattern: SettingsSchema.terraformDefaultProductionPattern, options: [.caseInsensitive])

    package static func isProduction(name: String) -> Bool {
        production.firstMatch(in: name, range: NSRange(name.startIndex..., in: name)) != nil
    }

    /// The names an engine goes by: its context, the host it is reached at.
    package static func names(of endpoint: DockerEndpoint) -> [String] {
        var names: [String] = []
        if let context = endpoint.context, context != "default" { names.append(context) }
        if let host = endpoint.remoteHost { names.append(host) }
        if case .ssh(let target) = endpoint.address, let user = target.user { names.append("\(user)@\(target.host)") }
        return names
    }

    /// What its name and address say, before any setting.
    package static func suggested(_ endpoint: DockerEndpoint) -> DockerEngineClass {
        if names(of: endpoint).contains(where: isProduction(name:)) { return .production }
        return endpoint.remoteHost == nil ? .local : .remote
    }

    /// The class in force: the suggested one, raised by a class set by hand.
    package static func classify(_ endpoint: DockerEndpoint, set: DockerEngineClass?) -> DockerEngineClass {
        max(suggested(endpoint), set ?? .local)
    }

    /// Its entry in `docker.engines`: by its context's name, else its host
    /// as written, else its address as `DOCKER_HOST` spells it.
    package static func settings(of endpoint: DockerEndpoint, in all: [String: DockerEngineSettings]) -> DockerEngineSettings {
        for key in [endpoint.context, endpoint.remoteHost, endpoint.host].compactMap(\.self) {
            if let found = all[key] { return found }
        }
        return DockerEngineSettings()
    }
}

/// A write Overterm (or an agent) is about to make on the engine.
package enum DockerWrite: Equatable, Sendable {
    /// Removing a container, image, volume, network, build record, model.
    case remove
    /// `docker compose down`.
    case down
    /// Clean Up's prunes.
    case prune
    /// A shell or a command inside a container.
    case exec
    case stop, restart
    /// What makes something new on the engine from outside it: Run, an
    /// image pulled, tagged or built. A plain question on production.
    case change
    /// Anything else that changes the engine: start, pause, compose up…
    case other

    package static func of(_ action: DockerEngine.ContainerAction) -> DockerWrite {
        switch action {
        case .stop, .kill: .stop
        case .restart: .restart
        default: .other
        }
    }
}

/// What a write asks first (DOCK-G1).
package enum DockerWriteGate: Equatable, Sendable {
    /// Today's flow, nothing more: a local or remote engine that isn't
    /// production.
    case none
    /// A plain question naming the engine: stop and restart on production.
    case plain
    /// The engine's name typed: remove, down, prune and exec on production.
    case typed(String)
    /// Not done: the engine is set `writable: false`.
    case refused(String)
}

/// The engine Overterm is connected to, as its writes see it: its class,
/// whether it may be written to, its name and where it is. Pure.
package struct DockerEngineGuard: Equatable, Sendable {
    package var engineClass: DockerEngineClass
    package var writable: Bool
    /// Its entry's `agentWrites`.
    package var agentWritesSet: Bool?
    /// The name a production write is typed with: its host, else its
    /// context, else the runtime's name.
    package var name: String
    /// What a question says it reaches (`DockerEndpoint.confirmationScope`).
    package var scope: String

    package init(engineClass: DockerEngineClass, writable: Bool = true, agentWritesSet: Bool? = nil, name: String, scope: String) {
        self.engineClass = engineClass
        self.writable = writable
        self.agentWritesSet = agentWritesSet
        self.name = name
        self.scope = scope
    }

    package init(endpoint: DockerEndpoint, runtime: DockerRuntime, settings all: [String: DockerEngineSettings]) {
        let settings = DockerEngineClassifier.settings(of: endpoint, in: all)
        engineClass = DockerEngineClassifier.classify(endpoint, set: settings.engineClass)
        writable = settings.writable ?? true
        agentWritesSet = settings.agentWrites
        let context = endpoint.context.flatMap { $0 == "default" ? nil : $0 }
        name = endpoint.remoteHost ?? context ?? runtime.name
        scope = endpoint.confirmationScope(runtime: runtime)
    }

    package var isProduction: Bool { engineClass == .production }

    /// What a question about a write says it reaches: production's mark first.
    package var questionScope: String { isProduction ? WriteConfirmation.productionMark + scope : scope }

    /// Why nothing may be written here, nil when it may.
    package var readOnlyReason: String? {
        writable ? nil : "\(name) is read-only in Settings ▸ Docker ▸ Engines (writable: false): nothing was changed."
    }

    /// What `write` asks first.
    package func gate(_ write: DockerWrite) -> DockerWriteGate {
        if let readOnlyReason { return .refused(readOnlyReason) }
        guard isProduction else { return .none }
        switch write {
        case .remove, .down, .prune, .exec: return .typed(name)
        case .stop, .restart, .change: return .plain
        case .other: return .none
        }
    }

    /// Whether agents may ask to change it: `docker.agentWrites` on, the
    /// engine writable, and — on a remote or production engine — its
    /// entry's `agentWrites: true`. The reason when not, nil when they may.
    package func agentRefusal(agentWrites: Bool) -> String? {
        guard agentWrites else { return "Agents only read Docker here. The user can let agents act in Settings ▸ Docker." }
        if let readOnlyReason { return readOnlyReason }
        if engineClass != .local, agentWritesSet != true {
            return
                "Agents don't change the \(engineClass == .production ? "production" : "remote") engine \(name): nothing was changed. The user can allow it with agentWrites: true in its docker.engines entry."
        }
        return nil
    }

    /// The label the engine's card shows, nil for a local writable one.
    package var label: String? {
        switch (engineClass, writable) {
        case (.production, true): "Production"
        case (.production, false): "Production · Read-only"
        case (_, false): "Read-only"
        default: nil
        }
    }
}

extension Settings {
    /// Each engine's own settings, by its context's name or its host.
    package var dockerEngines: [String: DockerEngineSettings] { DockerEngineSettings.all(from: value("docker.engines")) }
}

extension DockerModel {
    /// The engine connected now, as its writes see it; nil with none.
    package var engineGuard: DockerEngineGuard? {
        endpoint.map { DockerEngineGuard(endpoint: $0, runtime: runtime, settings: engineSettings()) }
    }
}
