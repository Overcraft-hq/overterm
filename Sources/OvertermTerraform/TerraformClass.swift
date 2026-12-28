import Foundation

/// What a root and workspace reach, and so what Overterm may do there
/// (analysis 5.1). A class belongs to a (root, workspace): one folder with
/// three workspaces can be three classes.
package enum TerraformClass: String, CaseIterable, Sendable, Comparable {
    case local, remote, production

    package var title: String {
        switch self {
        case .production: "Production"
        case .remote: "Remote"
        case .local: "Local"
        }
    }

    /// Higher is stricter: a class set by hand can only raise (5.1).
    private var rank: Int {
        switch self {
        case .local: 0
        case .remote: 1
        case .production: 2
        }
    }

    package static func < (a: TerraformClass, b: TerraformClass) -> Bool { a.rank < b.rank }
}

/// A root's own settings: its entry in `terraform.roots`, by its path in
/// the repository (`infra/envs/prod`). Read-only to Overterm; any agent can
/// write settings.json, so the setting is held until confirmed (5.8).
package struct TerraformRootSettings: Equatable, Sendable {
    /// Set by hand: production, or remote on a root that would be local.
    package var rootClass: TerraformClass?
    package var displayName: String?
    /// Whether Overterm may apply shown plans here (5.1, 5.3): yes unless
    /// it says no, on every class; `false` makes the root plan-only.
    package var writable = true

    package static let fields: [SettingField] = [
        SettingField(
            name: "class", kind: .choice([TerraformClass.production, .remote].map { SettingOption(value: $0.rawValue, label: $0.title) }),
            help: "production: red, and more asked before an apply — a root is production only when you say so. remote: a root Overterm would call local is remote instead."),
        SettingField(name: "displayName", kind: .text(placeholder: "", monospaced: false)),
        SettingField(
            name: "writable", kind: .toggle,
            help:
                "Whether Overterm may apply shown plans here, each asked first (production's with its name typed); unset, it may. Off: plan only. An agent's test with real providers on a remote root needs it set on."
        ),
    ]

    package init(rootClass: TerraformClass? = nil, displayName: String? = nil, writable: Bool = true) {
        self.rootClass = rootClass
        self.displayName = displayName
        self.writable = writable
    }

    package init(fields: [String: SettingValue]) {
        rootClass = fields["class"]?.string.flatMap(TerraformClass.init(rawValue:))
        displayName = fields["displayName"]?.string.flatMap { $0.trimmingCharacters(in: .whitespaces).isEmpty ? nil : $0 }
        writable = fields["writable"]?.bool ?? true
    }

    package static func all(from value: SettingValue?) -> [String: TerraformRootSettings] {
        (value?.entries ?? [:]).mapValues(TerraformRootSettings.init(fields:))
    }

    /// `path`'s entry in `roots`, whichever way its key is written (`key`).
    /// Every reader of an entry goes through here, so a root's class,
    /// plan-only or name isn't lost with a spelling. Pure.
    package static func entry<Value>(for path: String, in roots: [String: Value]) -> Value? {
        key(for: path, among: roots.keys).flatMap { roots[$0] }
    }

    /// `path`'s settings when more than one key names its folder
    /// (`envs/prod/` and `envs/dev/../prod`): the strongest guard of them
    /// all — production if any says so, plan only if any is — so a second
    /// spelling never loosens what the first one set. Pure.
    package static func entry(for path: String, in roots: [String: TerraformRootSettings]) -> TerraformRootSettings? {
        let keys = equivalentKeys(for: path, among: roots.keys)
        let entries = keys.compactMap { roots[$0] }
        guard var merged = entries.first else { return nil }
        let classes = entries.compactMap(\.rootClass)
        merged.rootClass = classes.contains(.production) ? .production : classes.first
        merged.writable = entries.allSatisfy(\.writable)
        merged.displayName = entries.lazy.compactMap(\.displayName).first
        return merged
    }

    /// Every key of `keys` that names `path`'s folder, the one written just
    /// so first, then the others sorted: the same folder said another way,
    /// or in other letters (`key`).
    package static func equivalentKeys(for path: String, among keys: some Collection<String>) -> [String] {
        let plain = plain(path)
        let others = keys.sorted().filter { $0 != path && Self.plain($0).caseInsensitiveCompare(plain) == .orderedSame }
        return (keys.contains(path) ? [path] : []) + others.filter { Self.plain($0) == plain } + others.filter { Self.plain($0) != plain }
    }

    /// Which of `keys` is `path`'s: the one written just so, else the same
    /// folder said another way — `./envs/prod`, `envs/prod/`,
    /// `envs/dev/../prod`, "." for the top, whose path is "" —, else in
    /// other letters: `Envs/Prod` is one folder with `envs/prod` on a
    /// Mac's disk.
    package static func key(for path: String, among keys: some Collection<String>) -> String? {
        if keys.contains(path) { return path }
        let plain = plain(path)
        let others = keys.sorted()
        return others.first { Self.plain($0) == plain } ?? others.first { Self.plain($0).caseInsensitiveCompare(plain) == .orderedSame }
    }

    private static func plain(_ path: String) -> String {
        var parts: [Substring] = []
        for part in path.trimmingCharacters(in: .whitespaces).split(separator: "/") where part != "." {
            if part == "..", let last = parts.last, last != ".." { parts.removeLast() } else { parts.append(part) }
        }
        return parts.joined(separator: "/")
    }
}

/// What a root names that the person's own production marks — the names
/// pattern, the accounts, a Kubernetes context's class — are matched
/// against, by name only: never a credential file, never Terraform run.
package struct TerraformSignals: Equatable, Sendable {
    /// The workspace the root selects (`.terraform/environment`, else `default`).
    package var workspace: String
    /// The root's path in its repository: `infra/envs/prod/network`.
    package var path: String
    /// The backend's location keys, the HCL's and the init record's.
    package var backends: [TerraformConfigFacts.Backend] = []
    /// The var files a run uses (`terraform.tfvars`, `*.auto.tfvars`, the
    /// ones chosen) and backend-config files, by name.
    package var varFiles: [String] = []
    /// `AWS_PROFILE` in the run's environment: the profile's name, never its contents.
    package var awsProfile: String?
    package var config = TerraformConfigFacts()
    /// The repository is a Terragrunt tree (`root.hcl` or a top-level
    /// `terragrunt.hcl`): its top folder `live` is structure, not a signal.
    package var terragruntTree = false
}

/// Which class a root and workspace are (5.1's precedence, first match wins):
///
/// 1. production, only where the person marked it: `terraform.productionPattern`
///    or an account of theirs matches, its literal Kubernetes context is
///    marked production, its class says so, or its state is one a mark
///    still standing made production in another root or worktree;
/// 2. remote by hand;
/// 3. local by the strict rule;
/// 4. remote.
///
/// Nothing is production by what it is called: with no mark there is none.
/// The branch is never matched: branches name the work, not the target.
package enum TerraformClassifier {
    /// The person's pattern; nil — nothing matches — when it is empty or
    /// doesn't compile, which Settings says (`SettingSpec.problem`).
    package static func pattern(_ setting: String) -> NSRegularExpression? {
        let trimmed = setting.trimmingCharacters(in: .whitespaces)
        return trimmed.isEmpty ? nil : try? NSRegularExpression(pattern: trimmed, options: [.caseInsensitive])
    }

    package static func matches(_ name: String, _ pattern: NSRegularExpression?) -> Bool {
        guard let pattern else { return false }
        return !name.isEmpty && pattern.firstMatch(in: name, range: NSRange(name.startIndex..., in: name)) != nil
    }

    /// What of the root one of the person's marks matches, said for the
    /// card ("workspace prod", "backend key prod/network.tfstate"), and
    /// which mark; nil when none does.
    package static func productionSignal(
        _ signals: TerraformSignals, pattern: NSRegularExpression?, accounts: Set<String>, kubeContexts: [String: KubeContextClass] = [:]
    ) -> (reason: String, mark: TerraformMark)? {
        let named = TerraformMark(.pattern, pattern?.pattern ?? "")
        if matches(signals.workspace, pattern) { return ("workspace \(signals.workspace)", named) }
        var path = signals.path
        if signals.terragruntTree, path == "live" || path.hasPrefix("live/") { path = String(path.dropFirst(4)) }
        if matches(path, pattern) { return ("path \(signals.path)", named) }
        for backend in signals.backends {
            for key in [
                "bucket", "key", "prefix", "workspace_key_prefix", "organization", "hostname", "address", "endpoint", "container_name",
                "storage_account_name", "profile", "role_arn", "secret_suffix", "namespace", "config_context", "path",
            ] {
                if let value = backend.settings[key], matches(value, pattern) { return ("backend \(key) \(value)", named) }
            }
            if let context = backend.settings["config_context"], isProductionContext(context, kubeContexts) {
                return ("backend config_context \(context), a Kubernetes context marked production", .init(.kubeContext, context))
            }
            if let name = backend.workspaceName, matches(name, pattern) { return ("backend workspace \(name)", named) }
            if let prefix = backend.workspacePrefix, matches(prefix, pattern) { return ("backend workspaces \(prefix)*", named) }
        }
        for file in signals.varFiles where matches(file, pattern) { return ("var file \(file)", named) }
        if let profile = signals.awsProfile, matches(profile, pattern) { return ("AWS_PROFILE \(profile)", named) }
        for provider in signals.config.providers {
            for key in ["profile", "role_arn", "project", "subscription_id", "config_context"] {
                if let value = provider.settings[key], matches(value, pattern) { return ("provider \(provider.name) \(key) \(value)", named) }
            }
            if let context = provider.settings["config_context"], isProductionContext(context, kubeContexts) {
                return ("provider \(provider.name) config_context \(context), a Kubernetes context marked production", .init(.kubeContext, context))
            }
        }
        for account in signals.config.accountIDs.sorted() where accounts.contains(account) { return ("account \(account)", .init(.account, account)) }
        for backend in signals.backends {
            if let arn = backend.settings["role_arn"], let account = accountID(in: arn), accounts.contains(account) { return ("account \(account)", .init(.account, account)) }
        }
        return nil
    }

    /// A literal Kubernetes context marked production in
    /// `kubernetes.contexts`. Never a kubeconfig read.
    package static func isProductionContext(_ context: String, _ kubeContexts: [String: KubeContextClass]) -> Bool {
        kubeContexts[context] == .production
    }

    private static func accountID(in arn: String) -> String? {
        let parts = arn.split(separator: ":", omittingEmptySubsequences: false)
        guard parts.count >= 5, parts[4].count == 12, parts[4].allSatisfy(\.isNumber) else { return nil }
        return String(parts[4])
    }

    /// An account's twelve digits, however a person writes them down:
    /// `1234-5678-9012` is how AWS' own pages show one. What isn't an
    /// account's number is kept as it is, and matches none.
    package static func account(_ text: String) -> String {
        let digits = text.filter { $0 != "-" && !$0.isWhitespace }
        return digits.count == 12 && digits.allSatisfy { $0.isASCII && $0.isNumber } ? digits : text
    }

    /// The providers a local root may use: (namespace, type) on either registry.
    package static let localProviders: Set<String> = ["null", "random", "local", "time", "tls", "terraform"]

    /// Why a root isn't local, or nil when it is (5.1, strict): a local
    /// backend inside the checkout, no provisioner, nothing that runs a
    /// command or reads the network, no other state read unless local
    /// inside the checkout, only the local providers, pinned by a lock file.
    package static func notLocal(
        config: TerraformConfigFacts, backend: TerraformConfigFacts.Backend, lockProviders: [TerraformLockFile.Provider]?, rootPath: String
    ) -> String? {
        guard backend.type == "local" else { return "its backend is \(backend.type)" }
        if let path = backend.settings["path"], !isInside(path, rootPath: rootPath) { return "its state is outside the checkout" }
        if let folder = backend.settings["workspace_dir"], !isInside(folder, rootPath: rootPath) { return "its state is outside the checkout" }
        if config.hasProvisioner { return "it has a provisioner" }
        for type in config.types {
            let bare = type.split(separator: ".").last.map(String.init) ?? type
            if bare == "local_command" { return "it runs a command (\(type))" }
            if type == "data.external" || type == "data.http" { return "it reads \(type)" }
        }
        for state in config.remoteStates {
            guard state.backend == "local", let path = state.path, isInside(path, rootPath: rootPath) else { return "it reads another state" }
        }
        let used = config.providerNames
        if let other = used.subtracting(localProviders).sorted().first { return "it uses the \(other) provider" }
        for source in config.requiredProviders.values {
            guard let provider = TerraformLockFile.Provider("registry.terraform.io/" + source) ?? TerraformLockFile.Provider(source),
                isLocalProvider(provider)
            else { return "it uses \(source)" }
        }
        let needsLock = used.subtracting(["terraform"])
        if !needsLock.isEmpty {
            guard let lockProviders else { return "its providers aren't pinned by a lock file" }
            for name in needsLock where !lockProviders.contains(where: { $0.type == name && isLocalProvider($0) }) {
                return "\(name) isn't in its lock file"
            }
        }
        if let lockProviders, let other = lockProviders.first(where: { !isLocalProvider($0) }) {
            return "its lock file has \(other.namespace)/\(other.type)"
        }
        return nil
    }

    private static func isLocalProvider(_ provider: TerraformLockFile.Provider) -> Bool {
        ["registry.terraform.io", "registry.opentofu.org"].contains(provider.host) && provider.namespace == "hashicorp"
            && localProviders.contains(provider.type)
    }

    /// A path in the root's config that stays inside the checkout: relative,
    /// and its `..` never climbing above the repository's top.
    package static func isInside(_ path: String, rootPath: String) -> Bool {
        guard !path.hasPrefix("/"), !path.hasPrefix("~"), !path.contains("${") else { return false }
        var depth = rootPath.split(separator: "/").count
        for part in path.split(separator: "/") {
            if part == ".." {
                depth -= 1
                if depth < 0 { return false }
            } else if part != "." {
                depth += 1
            }
        }
        return true
    }

    package struct Verdict: Equatable, Sendable {
        package var rootClass: TerraformClass
        /// Why, in words: what a mark matched, "set by hand", the local rule's.
        package var reason: String
        /// Production's own mark; nil when it is only its state's
        /// (`TerraformRootStore`), or it isn't production.
        package var mark: TerraformMark?

        package init(rootClass: TerraformClass, reason: String, mark: TerraformMark? = nil) {
            self.rootClass = rootClass
            self.reason = reason
            self.mark = mark
        }
    }

    package static func classify(
        _ signals: TerraformSignals, backend: TerraformConfigFacts.Backend, lockProviders: [TerraformLockFile.Provider]?,
        identities: [TerraformStateIdentity], productionIdentities: Set<TerraformStateIdentity>, set: TerraformClass?,
        pattern: NSRegularExpression?, accounts: Set<String>, kubeContexts: [String: KubeContextClass] = [:]
    ) -> Verdict {
        if let signal = productionSignal(signals, pattern: pattern, accounts: accounts, kubeContexts: kubeContexts) {
            return Verdict(rootClass: .production, reason: signal.reason, mark: signal.mark)
        }
        if set == .production {
            return Verdict(rootClass: .production, reason: "set by hand in terraform.roots", mark: TerraformMark(.root, signals.path))
        }
        if let identity = identities.first(where: { $0.isAmong(productionIdentities) }) {
            return Verdict(rootClass: .production, reason: "its state is one you marked production in another root or worktree (\(identity.backend))")
        }
        let whyNot = notLocal(config: signals.config, backend: backend, lockProviders: lockProviders, rootPath: signals.path)
        if set == .remote { return Verdict(rootClass: .remote, reason: "set by hand in terraform.roots") }
        if let whyNot { return Verdict(rootClass: .remote, reason: whyNot) }
        return Verdict(rootClass: .local, reason: "a local state and local providers only")
    }
}

/// One of the person's own words that something of Terraform's is
/// production: a root's class, the names pattern, an AWS account, a
/// Kubernetes context's class. A state remembered as production
/// (`TerraformRootStore`) is one only while the mark it came from stands.
package struct TerraformMark: Codable, Hashable, Sendable {
    package enum Kind: String, Codable, Sendable { case root, pattern, account, kubeContext }
    package var kind: Kind
    /// The root's path, the pattern, the account ID, the context's name.
    package var value: String

    package init(_ kind: Kind, _ value: String) {
        self.kind = kind
        self.value = value
    }

    /// Whether the settings still say it.
    package func stands(in settings: TerraformClassSettings) -> Bool {
        switch kind {
        case .root: TerraformRootSettings.entry(for: value, in: settings.roots)?.rootClass == .production
        case .pattern: TerraformClassifier.pattern(settings.pattern)?.pattern == value
        case .account: settings.accounts.contains(value)
        case .kubeContext: settings.kubeContexts[value] == .production
        }
    }
}

/// A state a mark made production, and the mark.
package struct TerraformMarkedIdentity: Codable, Hashable, Sendable {
    package var identity: TerraformStateIdentity
    package var mark: TerraformMark

    package init(_ identity: TerraformStateIdentity, _ mark: TerraformMark) {
        self.identity = identity
        self.mark = mark
    }
}
