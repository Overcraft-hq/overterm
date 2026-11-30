import Foundation

/// What leans on a resource the plan replaces, deletes or forgets (TF-N4:
/// the cause chain's other direction — not "why does this change" but "if
/// this goes, what feels it"). Pure, from what is already in hand:
///
/// - the plan's configuration: the resources whose attributes read it, the
///   root outputs whose expressions do (`TerraformPlan.references`,
///   `outputReferences`) — a module's references are its own, read
///   relative to its address;
/// - a state read the person made in the last 15 minutes, if any: the
///   objects whose `depends_on` names it — never a read started for this;
/// - the checkout's other roots whose `terraform_remote_state` names this
///   root's state by literal settings (a local path, an s3 bucket and
///   key…) — only what the files say literally, so "none found" is never
///   "nothing reads it".
package enum TerraformUsedBy {
    /// The most of each kind said.
    package static let limit = 30

    package struct Answer: Equatable, Sendable {
        /// Resources whose configuration reads it, by address.
        package var resources: [String] = []
        /// Root outputs whose expression reads it.
        package var outputs: [String] = []
        /// Objects whose `depends_on` in the state names it: nil when no
        /// state read of the last 15 minutes is at hand.
        package var dependents: [String]?
        /// The state read's age, said: `read 4 min ago`.
        package var stateAge: String?
        /// Other roots of the checkout that read this root's state.
        package var readers: [String] = []
        /// The checkout's roots were listed capped: readers may be missed.
        package var readersCapped = false

        package var isEmpty: Bool { resources.isEmpty && outputs.isEmpty && (dependents ?? []).isEmpty && readers.isEmpty }

        /// Lines, for the row's detail and the agents' tool.
        package var lines: [String] {
            var lines: [String] = []
            if !resources.isEmpty { lines.append("Read by: " + resources.joined(separator: ", ")) }
            if !outputs.isEmpty { lines.append("Outputs reading it: " + outputs.joined(separator: ", ")) }
            if let dependents {
                lines.append(
                    dependents.isEmpty
                        ? "No object's depends_on names it in the state" + (stateAge.map { " (\($0))" } ?? "") + "."
                        : "Depends on it in the state" + (stateAge.map { " (\($0))" } ?? "") + ": " + dependents.joined(separator: ", "))
            } else {
                lines.append("depends_on not checked: no state read of this root in the last 15 minutes.")
            }
            if !readers.isEmpty { lines.append("Roots that read this root's state (terraform_remote_state): " + readers.joined(separator: ", ")) }
            if readersCapped { lines.append("The checkout's roots were listed capped: another root may read this state.") }
            if resources.isEmpty && outputs.isEmpty && (dependents ?? []).isEmpty && readers.isEmpty {
                lines.append("Nothing found that uses it — only what the configuration and files say literally; a module's input or another repository may.")
            }
            return lines
        }
    }

    // MARK: The plan's configuration

    /// The configuration address of a resource instance: its index left
    /// out (`aws_subnet.a["x"]` → `aws_subnet.a`), its modules' indexes too.
    package static func configAddress(_ address: String) -> String {
        address.replacingOccurrences(of: #"\[[^\]]*\]"#, with: "", options: .regularExpression)
    }

    /// The module part of a configuration address: `module.a.module.b` of
    /// `module.a.module.b.aws_vpc.main`, nil for the root module's.
    package static func modulePrefix(_ address: String) -> String? {
        var parts = address.split(separator: ".").map(String.init)
        var prefix: [String] = []
        while parts.count > 2, parts[0] == "module" {
            prefix += parts.prefix(2)
            parts.removeFirst(2)
        }
        return prefix.isEmpty ? nil : prefix.joined(separator: ".")
    }

    /// Whether `reference` — as Terraform writes it, relative to `module` —
    /// reads `target` (a configuration address).
    package static func reads(_ reference: String, module: String?, target: String) -> Bool {
        let full = configAddress(module.map { $0 + "." + reference } ?? reference)
        return full == target || full.hasPrefix(target + ".")
    }

    /// The resources and outputs of `plan` whose configuration reads `address`.
    package static func inPlan(_ address: String, plan: TerraformPlan) -> (resources: [String], outputs: [String]) {
        let target = configAddress(address)
        var resources: [String] = []
        for (source, attributes) in plan.references where source != target {
            let module = modulePrefix(source)
            if attributes.values.contains(where: { $0.contains { reads($0, module: module, target: target) } }) { resources.append(source) }
        }
        let outputs = plan.outputReferences.filter { $0.value.contains { reads($0, module: nil, target: target) } }.map(\.key)
        return (Array(resources.sorted().prefix(limit)), Array(outputs.sorted().prefix(limit)))
    }

    // MARK: The state

    /// The objects of `state` whose `depends_on` names `address` (or the
    /// module that holds it, or a resource of a module it is).
    package static func inState(_ address: String, state: TerraformState) -> [String] {
        let target = configAddress(address)
        var found: [String] = []
        for resource in state.resources where configAddress(resource.address) != target {
            if resource.dependsOn.contains(where: { reads($0, module: nil, target: target) || target.hasPrefix(configAddress($0) + ".") }) {
                found.append(resource.address)
            }
        }
        return Array(Set(found).sorted().prefix(limit))
    }

    // MARK: Other roots

    /// A root as `readers` sees it: its folder, its backend, its remote states.
    package struct Root: Equatable, Sendable {
        package var name: String
        /// Its folder's absolute path.
        package var folder: String
        package var backend: TerraformConfigFacts.Backend
        package var remoteStates: [TerraformConfigFacts.RemoteState]

        package init(name: String, folder: String, backend: TerraformConfigFacts.Backend, remoteStates: [TerraformConfigFacts.RemoteState]) {
            self.name = name
            self.folder = folder
            self.backend = backend
            self.remoteStates = remoteStates
        }
    }

    /// The keys that say which state a backend holds, by its type.
    package static let identifying: [String: [String]] = [
        "s3": ["bucket", "key"], "gcs": ["bucket", "prefix"], "azurerm": ["storage_account_name", "container_name", "key"], "http": ["address"],
        "consul": ["path"], "pg": ["schema_name"], "kubernetes": ["secret_suffix", "namespace"], "cos": ["bucket", "prefix", "key"], "oss": ["bucket", "prefix", "key"],
    ]

    /// The other roots whose `terraform_remote_state` reads `root`'s state,
    /// by literal settings only: a local backend's file by its path from the
    /// reader's folder; any other by its type and every identifying key it
    /// has, equal — none of them missing on either side.
    package static func readers(of root: Root, among others: [Root]) -> [String] {
        var found: [String] = []
        for other in others where other.folder != root.folder {
            if other.remoteStates.contains(where: { reads($0, from: other.folder, root: root) }) { found.append(other.name) }
        }
        return Array(found.sorted().prefix(limit))
    }

    private static func reads(_ remote: TerraformConfigFacts.RemoteState, from folder: String, root: Root) -> Bool {
        guard let type = remote.backend, type == root.backend.type else { return false }
        if type == "local" {
            let file = (root.backend.settings["path"] ?? "terraform.tfstate")
            let rootState = URL(fileURLWithPath: file, relativeTo: URL(fileURLWithPath: root.folder, isDirectory: true)).standardizedFileURL.path
            let read = URL(fileURLWithPath: remote.path ?? "terraform.tfstate", relativeTo: URL(fileURLWithPath: folder, isDirectory: true)).standardizedFileURL.path
            return remote.path != nil && read == rootState
        }
        guard let keys = identifying[type] else { return false }
        var compared = 0
        for key in keys {
            guard let mine = root.backend.settings[key], let theirs = remote.settings[key] else { return false }
            guard mine == theirs else { return false }
            compared += 1
        }
        return compared > 0
    }

    // MARK: Together

    package static func answer(
        _ address: String, plan: TerraformPlan, state: TerraformState?, stateAge: String?, readers: [String], readersCapped: Bool
    ) -> Answer {
        let configured = inPlan(address, plan: plan)
        return Answer(
            resources: configured.resources, outputs: configured.outputs, dependents: state.map { inState(address, state: $0) }, stateAge: state == nil ? nil : stateAge,
            readers: readers, readersCapped: readersCapped)
    }
}
