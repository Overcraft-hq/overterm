import Foundation

/// What the class decision reads from Settings, taken once on the main
/// thread and handed to the readers (never `Settings.shared` off it).
package struct TerraformClassSettings: Equatable, Sendable {
    package var pattern: String = ""
    package var accounts: Set<String> = []
    package var roots: [String: TerraformRootSettings] = [:]
    /// `kubernetes.contexts`' classes set by hand: a Kubernetes backend's or
    /// provider's literal `config_context` marked production makes its root so.
    package var kubeContexts: [String: KubeContextClass] = [:]

    /// The marks nobody could understand, in words (`Settings.marksNotRead`):
    /// while there is one, nothing says of a root that it isn't production.
    package var notRead: [String] = []

    /// Why an agent is held back as on production, or nil.
    package var notReadRefusal: String? {
        notRead.first.map { "Overterm can't tell what is production: \($0). Until the person mends that in Settings, an agent is held back as on production" }
    }

    package var regex: NSRegularExpression? { TerraformClassifier.pattern(pattern) }

    /// Whether the person marked anything production that a root could be:
    /// without one no root is, read or not. One that couldn't be
    /// understood is no "nothing".
    package var marksProduction: Bool {
        !notRead.isEmpty || roots.values.contains { $0.rootClass == .production } || regex != nil || !accounts.isEmpty || kubeContexts.values.contains(.production)
    }

    @MainActor package static var current: TerraformClassSettings {
        let settings = Settings.shared
        return TerraformClassSettings(
            pattern: settings.terraformProductionPattern, accounts: Set(settings.terraformProductionAccounts.map(TerraformClassifier.account)), roots: settings.terraformRoots,
            kubeContexts: settings.kubernetesContexts.compactMapValues(\.contextClass),
            notRead: SettingsMarks.keys.compactMap { settings.marksNotRead[$0] })
    }
}

/// One root as the rail and the pane header say it (6.1, 6.2): its name,
/// class and why, the workspace, the backend, the identity — and what
/// other worktrees of the repository say of the same root. Pure, from the
/// facts read.
package struct TerraformRootCard: Equatable, Sendable, Identifiable {
    package var path: String
    /// `terraform.roots`' display name, else the path ("." for the top).
    package var name: String
    package var folder: URL
    package var kind: TerraformFolderKind
    package var facts: TerraformRootFacts
    package var backendSummary: String
    package var identity: TerraformStateIdentity?
    package var verdict: TerraformClassifier.Verdict
    /// Each local workspace's class, the selected one's included.
    package var workspaceClasses: [String: TerraformClass] = [:]
    package var backendChanged = false
    /// A local backend's state missing here but in another worktree's
    /// same root: that worktree's name (3.7).
    package var stateElsewhere: String?
    /// The other worktrees whose same root has this identity ("also in `bump-eks`").
    package var sharedWith: [String] = []
    /// How its lock file differs from the same root's in other worktrees
    /// (2.8, stage 2b): "aws 5.80.0 here, 6.2.0 in `main`".
    package var lockDrift: [TerraformLockDrift.Drift] = []
    /// Changed in this branch, directly or through a module it calls.
    package var touched = false
    /// The modules it calls, by path.
    package var modules: [String] = []
    /// The identities of its production workspaces, each with the mark that
    /// makes it so — never only the shell's `AWS_PROFILE`, which says
    /// nothing about this state: kept by `TerraformRootStore` (5.1).
    package var rememberedIdentities: [TerraformMarkedIdentity] = []
    /// The binary's version, once asked (`version -json`), and the pill's mismatch.
    package var version: String?
    package var versionMismatch: String?
    /// The checkout is a Terragrunt tree (`root.hcl`): a signal the class reads, kept to decide it again at a run.
    package var terragruntTree = false

    package init(
        path: String, name: String, folder: URL, kind: TerraformFolderKind, facts: TerraformRootFacts, backendSummary: String, identity: TerraformStateIdentity? = nil,
        verdict: TerraformClassifier.Verdict, workspaceClasses: [String: TerraformClass] = [:], backendChanged: Bool = false, stateElsewhere: String? = nil, sharedWith: [String] = [],
        lockDrift: [TerraformLockDrift.Drift] = [], touched: Bool = false, modules: [String] = [], rememberedIdentities: [TerraformMarkedIdentity] = [], version: String? = nil,
        versionMismatch: String? = nil, terragruntTree: Bool = false
    ) {
        self.path = path
        self.name = name
        self.folder = folder
        self.kind = kind
        self.facts = facts
        self.backendSummary = backendSummary
        self.identity = identity
        self.verdict = verdict
        self.workspaceClasses = workspaceClasses
        self.backendChanged = backendChanged
        self.stateElsewhere = stateElsewhere
        self.sharedWith = sharedWith
        self.lockDrift = lockDrift
        self.touched = touched
        self.modules = modules
        self.rememberedIdentities = rememberedIdentities
        self.version = version
        self.versionMismatch = versionMismatch
        self.terragruntTree = terragruntTree
    }

    package var id: String { path }
    package var workspace: String { facts.workspace }
    package var rootClass: TerraformClass { verdict.rootClass }
    package var isProduction: Bool { rootClass == .production }

    /// The signals of a root, by name.
    package static func signals(
        path: String, facts: TerraformRootFacts, workspace: String? = nil, varFiles: [String], awsProfile: String?, terragruntTree: Bool
    ) -> TerraformSignals {
        TerraformSignals(
            workspace: workspace ?? facts.workspace, path: path, backends: [facts.config.backend, facts.initRecord].compactMap { $0 },
            varFiles: varFiles, awsProfile: awsProfile, config: facts.config, terragruntTree: terragruntTree)
    }

    /// The class of `facts`' root for `workspace` (its own by default), and
    /// the state in effect. A backend changed in the files but not yet
    /// initialised is asked about too: the next `init` goes there.
    package static func verdict(
        path: String, folder: URL, facts: TerraformRootFacts, workspace: String? = nil, varFiles: [String], awsProfile: String?,
        terragruntTree: Bool, settings: TerraformClassSettings, productionIdentities: Set<TerraformStateIdentity>
    ) -> (TerraformClassifier.Verdict, TerraformStateIdentity?) {
        let workspace = workspace ?? facts.workspace
        let backend = facts.backend
        let identity = TerraformStateIdentity.of(backend: backend, workspace: workspace, root: folder)
        let signals = signals(path: path, facts: facts, workspace: workspace, varFiles: varFiles, awsProfile: awsProfile, terragruntTree: terragruntTree)
        let verdict = TerraformClassifier.classify(
            signals, backend: backend, lockProviders: facts.lockProviders,
            identities: backends(of: facts).compactMap { state(in: $0, of: facts, workspace: workspace, root: folder) },
            productionIdentities: productionIdentities,
            set: TerraformRootSettings.entry(for: path, in: settings.roots)?.rootClass, pattern: settings.regex,
            accounts: settings.accounts, kubeContexts: settings.kubeContexts)
        return (verdict, identity)
    }

    /// The backends a root names: `init`'s record, which is what terraform
    /// reads now, and the files', where they say another one.
    private static func backends(of facts: TerraformRootFacts) -> [TerraformConfigFacts.Backend] {
        var backends = [facts.backend]
        if let config = facts.config.backend, config != facts.backend { backends.append(config) }
        return backends
    }

    /// The state `backend` has, its store unknown where no init has said one
    /// and the files don't: `init` may be given it by `-backend-config`.
    private static func state(in backend: TerraformConfigFacts.Backend, of facts: TerraformRootFacts, workspace: String, root: URL) -> TerraformStateIdentity? {
        var identity = TerraformStateIdentity.of(backend: backend, workspace: workspace, root: root)
        if facts.initRecord == nil, backend.settings["endpoint"] == nil { identity?.server = nil }
        return identity
    }

    /// The states to remember as production, each with its mark: production
    /// by a mark on something tied to the root or that very state — its
    /// workspace, path, backend, var files, providers, its class. Never by
    /// what the root's other backend names: a root moving from a
    /// development bucket to production's leaves a state behind that is
    /// none. And not by `AWS_PROFILE` alone, the environment's (the app's
    /// login shell's, or a process's), which follows whoever exported it
    /// rather than the state: one `export AWS_PROFILE=acme-prod-admin`
    /// would otherwise make every state production for good.
    package static func identitiesToRemember(
        path: String, folder: URL, facts: TerraformRootFacts, workspace: String, varFiles: [String], terragruntTree: Bool,
        settings: TerraformClassSettings
    ) -> [TerraformMarkedIdentity] {
        let now = state(in: facts.backend, of: facts, workspace: workspace, root: folder)
        return backends(of: facts).compactMap { backend in
            guard let identity = state(in: backend, of: facts, workspace: workspace, root: folder) else { return nil }
            // The files leave out the store that `init` was given: that is no other state.
            if backend != facts.backend, backend.settings["endpoint"] == nil, identity != now, identity.ofAnyStore == now?.ofAnyStore { return nil }
            var signals = signals(path: path, facts: facts, workspace: workspace, varFiles: varFiles, awsProfile: nil, terragruntTree: terragruntTree)
            signals.backends = [backend]
            let verdict = TerraformClassifier.classify(
                signals, backend: backend, lockProviders: facts.lockProviders, identities: [], productionIdentities: [],
                set: TerraformRootSettings.entry(for: path, in: settings.roots)?.rootClass, pattern: settings.regex,
                accounts: settings.accounts, kubeContexts: settings.kubeContexts)
            return verdict.mark.map { TerraformMarkedIdentity(identity, $0) }
        }
    }

    package static func make(
        folder root: TerraformRootFolder, at url: URL, facts: TerraformRootFacts, awsProfile: String?, terragruntTree: Bool,
        settings: TerraformClassSettings, productionIdentities: Set<TerraformStateIdentity>
    ) -> TerraformRootCard {
        let path = root.path
        let (verdict, identity) = verdict(
            path: path, folder: url, facts: facts, varFiles: root.autoVarFiles, awsProfile: awsProfile, terragruntTree: terragruntTree,
            settings: settings, productionIdentities: productionIdentities)
        var card = TerraformRootCard(
            path: path, name: TerraformRootSettings.entry(for: path, in: settings.roots)?.displayName ?? (path.isEmpty ? "." : path), folder: url, kind: root.kind, facts: facts,
            backendSummary: TerraformStateIdentity.summary(of: facts.backend, workspace: facts.workspace), identity: identity, verdict: verdict)
        card.backendChanged = TerraformStateIdentity.changedSinceInit(config: facts.config.backend, record: facts.initRecord)
        card.terragruntTree = terragruntTree
        for workspace in Set(facts.localWorkspaces + [facts.workspace, "default"]).sorted() {
            let (each, _) = Self.verdict(
                path: path, folder: url, facts: facts, workspace: workspace, varFiles: root.autoVarFiles, awsProfile: awsProfile,
                terragruntTree: terragruntTree, settings: settings, productionIdentities: productionIdentities)
            card.workspaceClasses[workspace] = each.rootClass
            card.rememberedIdentities += identitiesToRemember(
                path: path, folder: url, facts: facts, workspace: workspace, varFiles: root.autoVarFiles, terragruntTree: terragruntTree,
                settings: settings)
        }
        return card
    }
}

/// What the user's shell sets that decides silently which state a run
/// touches (4.5): said on the card, never used.
package struct TerraformInheritedEnvironment: Equatable, Sendable {
    package var workspace: String?
    package var dataDir: String?
    /// The profile's name only: what Overterm's runs and a terminal's
    /// terraform use. Matched against the person's pattern while set (5.1), never remembered.
    package var awsProfile: String?

    package init(_ environment: [String: String]) {
        workspace = environment["TF_WORKSPACE"].flatMap { $0.isEmpty ? nil : $0 }
        dataDir = environment["TF_DATA_DIR"].flatMap { $0.isEmpty ? nil : $0 }
        awsProfile = environment["AWS_PROFILE"].flatMap { $0.isEmpty ? nil : $0 }
    }

    package var notes: [String] {
        var notes: [String] = []
        if let workspace {
            notes.append("Your shell sets TF_WORKSPACE=\(workspace): a terraform typed in a terminal uses it, whatever the root selects.")
        }
        if dataDir != nil { notes.append("Your shell sets TF_DATA_DIR: Overterm uses each root's own .terraform; a terminal's terraform uses yours.") }
        if let awsProfile {
            notes.append(
                "Your shell sets AWS_PROFILE=\(awsProfile): Overterm's runs and a terminal's terraform use it. One your production names match makes every root here production while it is set — and only then."
            )
        }
        return notes
    }
}

extension TerraformRootCard {
    /// The binary Overterm's runs use, as far as the card can tell without
    /// asking the shell: `terraform.path` when set — a guarded run's is
    /// `OVERTERM_TERRAFORM`'s, never a tofu.
    @MainActor package static var configuredBinary: String? {
        AppEnvironment.guardsTerraform ? nil : Settings.shared.terraformPath
    }

    /// Why Overterm's plan or init doesn't start in this root because it
    /// is OpenTofu's (TF-G8), or nil.
    @MainActor package var openTofuRefusal: String? { TerraformOpenTofu.refusal(facts.openTofu, binary: Self.configuredBinary) }
}
