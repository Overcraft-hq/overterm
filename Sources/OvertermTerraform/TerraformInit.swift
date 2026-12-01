import Foundation

/// What `init` would fetch, read statically before the person's click
/// (analysis 4.13, 5.9): each provider's source and whether the lock file
/// pins it, each module's source and version — flagging what isn't a
/// registry source with an exact version (a branch ref, a bare git URL,
/// an `http://` source) and a provider the lock file doesn't list. The
/// lock file pins providers only; a `?ref=main` module changes under the
/// same lock file. Pure.
package enum TerraformInitPlan {
    package struct Item: Equatable, Sendable, Identifiable {
        package enum Kind: String, Sendable { case provider, module }
        package var kind: Kind
        package var name: String
        package var source: String
        package var version: String?
        /// Why it is worth a look, or nil.
        package var flag: String?
        package var id: String { kind.rawValue + "." + name + "." + source }
    }

    package static func items(config: TerraformConfigFacts, lockProviders: [TerraformLockFile.Provider]?) -> [Item] {
        var items: [Item] = []
        let locked = Set((lockProviders ?? []).map { "\($0.namespace)/\($0.type)" })
        let lockedTypes = Set((lockProviders ?? []).map(\.type))
        for (name, source) in config.requiredProviders.sorted(by: { $0.key < $1.key }) {
            let parts = source.lowercased().split(separator: "/").map(String.init)
            let short = parts.suffix(2).joined(separator: "/")
            let pinned = locked.contains(short) || (parts.count == 1 && lockedTypes.contains(parts[0]))
            items.append(
                Item(
                    kind: .provider, name: name, source: source,
                    flag: pinned
                        ? nil : "not in .terraform.lock.hcl: init with -lockfile=readonly refuses it — Add Missing Providers… locks it, asked first (or init in a terminal), then review the lock file")
            )
        }
        for source in Set(config.moduleSources).sorted() where !TerraformRunRisks.isLocal(source) {
            let version = config.moduleVersions[source]
            items.append(Item(kind: .module, name: moduleName(source), source: source, version: version, flag: moduleFlag(source, version: version)))
        }
        return items
    }

    package static func moduleName(_ source: String) -> String {
        let trimmed = source.split(separator: "?").first.map(String.init) ?? source
        return trimmed.split(separator: "/").last.map(String.init) ?? source
    }

    /// Why a module source is worth a look, or nil for a registry module
    /// at an exact version.
    package static func moduleFlag(_ source: String, version: String?) -> String? {
        let lower = source.lowercased()
        if lower.hasPrefix("http://") || lower.contains("::http://") { return "fetched over plain HTTP" }
        if let ref = lower.range(of: "?ref=").map({ String(lower[$0.upperBound...]) }) {
            let value = ref.split(separator: "&").first.map(String.init) ?? ref
            let isTag = value.range(of: #"^v?\d+(\.\d+)*$"#, options: .regularExpression) != nil
            let isCommit = value.range(of: #"^[0-9a-f]{40}$"#, options: .regularExpression) != nil
            if !isTag && !isCommit { return "a branch ref (\(value)): it changes under the same lock file" }
            return nil
        }
        if lower.hasPrefix("git::") || lower.hasPrefix("git@") || lower.hasPrefix("github.com/") || lower.hasPrefix("bitbucket.org/")
            || lower.hasPrefix("hg::") || lower.hasPrefix("s3::") || lower.hasPrefix("gcs::") || lower.hasPrefix("https://")
        {
            return "not a registry source, and no ref: whatever is there when init runs"
        }
        guard isRegistry(source) else { return "not a registry source" }
        guard let version else { return "no version: the newest is fetched" }
        let exact = version.range(of: #"^=?\s*v?\d+\.\d+\.\d+[^\s,~><]*$"#, options: .regularExpression) != nil
        return exact ? nil : "version \(version) isn't exact"
    }

    /// `namespace/name/provider`, or with a host in front.
    package static func isRegistry(_ source: String) -> Bool {
        let parts = source.split(separator: "/")
        guard (3...4).contains(parts.count), !source.contains("::"), !source.contains(":") || parts.count == 4 else { return false }
        return parts.allSatisfy { !$0.isEmpty && !$0.contains("?") }
    }

    /// Whether the plugin cache is offered at this Init (4.13, D-17): the
    /// person never answered, two worktrees of this repository have
    /// Terraform roots, and the user configures no CLI of their own.
    package static func offersCache(answered: Bool, worktreesWithRoots: Int, userConfiguresCLI: Bool) -> Bool {
        !answered && worktreesWithRoots >= 2 && !userConfiguresCLI
    }
}

/// Upgrade Providers… and Add Missing Providers… (TF-G5, analysis 2.1's
/// Init row, 4.13, 5.9): the two inits that write `.terraform.lock.hcl`
/// (`TerraformCommands.LockFileWrite`). Asked every time — the registry's
/// code is fetched and run — with what will be fetched and what the lock
/// file holds now; afterwards each provider's change said ("aws 5.80.0 →
/// 6.2.0"), the file itself in the changes pane like any edit. Never an
/// agent's, never in an OpenTofu root, whatever binary runs. Pure.
package enum TerraformProviderUpgrade {
    /// One provider's locked version, before and after.
    package struct Change: Equatable, Sendable {
        /// As a person says it: `aws`, `globex/acme` (`TerraformLockDrift.shortName`).
        package var provider: String
        package var before: String?
        package var after: String?

        package var said: String {
            switch (before, after) {
            case (let before?, let after?): "\(provider) \(before) → \(after)"
            case (nil, let after?): "\(provider) \(after) (new)"
            case (let before?, nil): "\(provider) \(before) (removed)"
            case (nil, nil): provider
            }
        }
    }

    /// What changed between two readings of the lock file (each address →
    /// version, nil without a file): only providers whose version moved.
    package static func changes(before: [String: String]?, after: [String: String]?) -> [Change] {
        let before = before ?? [:]
        let after = after ?? [:]
        return Set(before.keys).union(after.keys).sorted().compactMap { address in
            guard before[address] != after[address] else { return nil }
            return Change(provider: TerraformLockDrift.shortName(address), before: before[address], after: after[address])
        }
    }

    /// The run's last word on the lock file.
    package static func sentence(_ changes: [Change]) -> String {
        guard !changes.isEmpty else { return "No provider's version changed in .terraform.lock.hcl." }
        let listed = changes.prefix(8).map(\.said).joined(separator: ", ")
        return "Lock file: " + listed + (changes.count > 8 ? ", and \(changes.count - 8) more" : "") + " — the file's diff is in the changes pane."
    }

    /// Why it can't run here, or nil: an agent never; an OpenTofu root
    /// never, even when tofu is the binary (tofu's lock file is its own).
    package static func refusal(agent: String?, openTofu: TerraformOpenTofu.Sign?) -> String? {
        if agent != nil { return "Only you can change a root's lock file: an agent's run never writes it." }
        if let openTofu {
            return "This is an OpenTofu root (\(openTofu.reason)): Overterm doesn't write its lock file — run tofu init -upgrade in a terminal in the root"
        }
        return nil
    }

    /// The question, every time: the fetch list (`TerraformInitPlan.items`),
    /// what the lock file locks now, what the run will write.
    package static func question(
        _ write: TerraformCommands.LockFileWrite, root: String, production: Bool, items: [TerraformInitPlan.Item], locked: [String: String]?
    ) -> TerraformPlanGate.Question {
        var detail = items.isEmpty ? "Nothing to fetch: no provider or module outside the root.\n" : "What init fetches:\n"
        detail += items.prefix(30).map { item in
            "• \(item.kind == .provider ? "provider" : "module") \(item.name) — \(item.source)" + (item.version.map { " \($0)" } ?? "")
                + (item.flag.map { "\n   ⚠ \($0)" } ?? "")
        }.joined(separator: "\n")
        if items.count > 30 { detail += "\n• and \(items.count - 30) more" }
        let now = (locked ?? [:]).map { "\(TerraformLockDrift.shortName($0.key)) \($0.value)" }.sorted()
        detail += "\n\nThe lock file locks now: " + (locked == nil ? "nothing (no .terraform.lock.hcl)" : now.isEmpty ? "no provider" : now.prefix(12).joined(separator: ", "))
        switch write {
        case .upgrade:
            detail +=
                "\n\nterraform init -upgrade: each provider and module goes to the newest version its constraints allow, and .terraform.lock.hcl is rewritten. Each provider's change is said when it ends; the file's diff shows in the changes pane — commit it or revert it there."
        case .addMissing:
            detail +=
                "\n\nterraform init without -lockfile=readonly: the providers the lock file lacks are locked, the others kept at their versions. The file's diff shows in the changes pane."
        }
        detail += "\n\nProviders are programs fetched from their registry that run with your credentials."
        let title = write == .upgrade ? "Upgrade \(root)'s providers?" : "Add \(root)'s missing providers to its lock file?"
        return TerraformPlanGate.Question(title: title, detail: detail, button: write == .upgrade ? "Upgrade" : "Add to Lock File", production: production)
    }
}
