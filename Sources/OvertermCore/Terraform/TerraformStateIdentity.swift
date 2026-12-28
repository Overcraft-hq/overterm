import Foundation

/// Which state a root and workspace read and write (analysis 4.11): the
/// backend's type and its location keys, the workspace folded in as each
/// backend does. Two roots with one identity share their state — in two
/// worktrees, or under two folder names — and production follows the
/// identity (5.1). Pure.
package struct TerraformStateIdentity: Hashable, Codable, Sendable, CustomStringConvertible {
    /// `terraform`; `tofu` later (stage 3) — an OpenTofu root is refused its plan and init until then (`TerraformOpenTofu`).
    package var product: String
    package var backend: String
    /// The location, as one string per backend: `acme-tfstate/env:/acme-stage/net.tfstate`.
    package var location: String
    /// Of an `s3`: whose bucket it is, a store's own address as `location`
    /// begins with it, `""` for Amazon's. Nil where nobody knows: 2.0.6 and
    /// older wrote no store down, and before an init the files may not say
    /// one that `-backend-config` will.
    package var server: String?

    package init(product: String, backend: String, location: String, server: String? = nil) {
        self.product = product
        self.backend = backend
        self.location = location
        self.server = server
    }

    package var description: String { "\(product) \(backend) \(location)" }

    /// The same without its store, as 2.0.6 and older wrote it down.
    package var ofAnyStore: TerraformStateIdentity {
        var any = self
        any.server = nil
        if let server, !server.isEmpty, location.hasPrefix(server + "/") { any.location = String(location.dropFirst(server.count + 1)) }
        return any
    }

    /// Whether it is, or may be, one of `states`: where either's store
    /// isn't known, the same bucket and key are enough.
    package func isAmong(_ states: Set<TerraformStateIdentity>) -> Bool {
        if states.contains(self) { return true }
        guard backend == "s3" else { return false }
        guard server != nil else { return states.contains { $0.backend == "s3" && $0.ofAnyStore == self } }
        // By this version's location too: an older one that wrote the file again left out whose it is.
        var unsaid = self
        unsaid.server = nil
        return states.contains(ofAnyStore) || states.contains(unsaid)
    }

    /// The identity of `backend` for `workspace`, `root` being the
    /// root's absolute folder (a local backend's state is a file in it).
    /// Nil when the backend's keys don't say where its state is: a
    /// partial configuration (`-backend-config` files, never read), `pg`
    /// (its location is in a connection string, a secret).
    package static func of(backend: TerraformConfigFacts.Backend?, workspace: String, root: URL, product: String = "terraform") -> TerraformStateIdentity? {
        let backend = backend ?? TerraformConfigFacts.Backend(type: "local")
        let settings = backend.settings
        let isDefault = workspace == "default"
        func make(_ location: String) -> TerraformStateIdentity { TerraformStateIdentity(product: product, backend: backend.type, location: location) }
        switch backend.type {
        case "local":
            return make(localStatePath(backend: backend, workspace: workspace, root: root).path)
        case "s3":
            guard let bucket = settings["bucket"], let key = settings["key"] else { return nil }
            let prefix = settings["workspace_key_prefix"] ?? "env:"
            let server = settings["endpoint"].flatMap(ownServer) ?? ""
            var identity = make((server.isEmpty ? "" : server + "/") + bucket + "/" + (isDefault ? key : "\(prefix)/\(workspace)/\(key)"))
            identity.server = server
            return identity
        case "gcs":
            guard let bucket = settings["bucket"] else { return nil }
            let prefix = settings["prefix"].map { $0.hasSuffix("/") ? String($0.dropLast()) : $0 } ?? ""
            return make(bucket + "/" + (prefix.isEmpty ? "" : prefix + "/") + "\(workspace).tfstate")
        case "azurerm":
            guard let account = settings["storage_account_name"], let container = settings["container_name"], let key = settings["key"] else { return nil }
            return make("\(account)/\(container)/" + (isDefault ? key : "\(key)env:\(workspace)"))
        case "kubernetes":
            guard let suffix = settings["secret_suffix"] else { return nil }
            return make((settings["namespace"].map { $0 + "/" } ?? "") + "tfstate-\(workspace)-\(suffix)")
        case "http":
            guard let address = settings["address"], let url = URL(string: address), let host = url.host else { return nil }
            // Host and path only: a URL's credentials and query never key anything.
            return make(host + (url.port.map { ":\($0)" } ?? "") + url.path)
        case "cloud", "remote":
            guard let organization = settings["organization"] else { return nil }
            if let name = backend.workspaceName { return make("\(organization)/\(name)") }
            if let prefix = backend.workspacePrefix { return make("\(organization)/\(prefix)\(workspace)") }
            return backend.workspaceTags ? make("\(organization)/\(workspace)") : nil
        default:
            return nil
        }
    }

    /// Where a local backend keeps `workspace`'s state: `path` (default
    /// `terraform.tfstate`) for `default` only; any other under
    /// `<workspace_dir, default terraform.tfstate.d>/<ws>/terraform.tfstate`
    /// (spike 28). Relative to the root.
    package static func localStatePath(backend: TerraformConfigFacts.Backend?, workspace: String, root: URL) -> URL {
        let settings = backend?.settings ?? [:]
        func resolved(_ path: String) -> URL {
            path.hasPrefix("/") ? URL(fileURLWithPath: path) : root.appendingPathComponent(path)
        }
        if workspace == "default" { return resolved(settings["path"] ?? "terraform.tfstate").standardizedFileURL }
        let folder = settings["workspace_dir"] ?? "terraform.tfstate.d"
        return resolved(folder).appendingPathComponent(workspace).appendingPathComponent("terraform.tfstate").standardizedFileURL
    }

    /// Whose buckets an `s3` means, where they aren't Amazon's: every
    /// server has its own. Amazon's have one name each for all who use
    /// them, whichever of its addresses is asked.
    private static func ownServer(_ endpoint: String) -> String? {
        guard let url = URL(string: endpoint.contains("://") ? endpoint : "http://" + endpoint), let host = url.host?.lowercased() else { return nil }
        if [".amazonaws.com", ".amazonaws.com.cn", ".api.aws"].contains(where: host.hasSuffix) { return nil }
        let port = url.port.flatMap { $0 == (url.scheme?.lowercased() == "https" ? 443 : 80) ? nil : ":\($0)" } ?? ""
        return host + port + (url.path.hasSuffix("/") ? String(url.path.dropLast()) : url.path)
    }

    /// The backend as the root chip says it (6.2): `s3 · acme-tfstate/prod/network.tfstate · eu-west-1`,
    /// `cloud · globex/net-prod`, `local · terraform.tfstate`.
    package static func summary(of backend: TerraformConfigFacts.Backend?, workspace: String) -> String {
        let backend = backend ?? TerraformConfigFacts.Backend(type: "local")
        let settings = backend.settings
        var parts = [backend.type]
        switch backend.type {
        case "local":
            if workspace == "default" {
                parts.append(settings["path"] ?? "terraform.tfstate")
            } else {
                parts.append("\(settings["workspace_dir"] ?? "terraform.tfstate.d")/\(workspace)/terraform.tfstate")
            }
        case "s3":
            if let bucket = settings["bucket"] { parts.append(bucket + (settings["key"].map { "/" + $0 } ?? "")) }
            if let region = settings["region"] { parts.append(region) }
        case "gcs":
            if let bucket = settings["bucket"] { parts.append(bucket + (settings["prefix"].map { "/" + $0 } ?? "")) }
        case "azurerm":
            if let account = settings["storage_account_name"] {
                parts.append(account + (settings["container_name"].map { "/" + $0 } ?? "") + (settings["key"].map { "/" + $0 } ?? ""))
            }
        case "cloud", "remote":
            if let organization = settings["organization"] {
                parts.append(organization + (backend.workspaceName.map { "/" + $0 } ?? backend.workspacePrefix.map { "/\($0)*" } ?? ""))
            }
        case "http":
            if let address = settings["address"], let url = URL(string: address), let host = url.host { parts.append(host + url.path) }
        case "kubernetes":
            if let suffix = settings["secret_suffix"] { parts.append("tfstate-\(workspace)-\(suffix)") }
        default:
            break
        }
        return parts.joined(separator: " · ")
    }

    /// The backend in effect: the init record's when `init` has run (it is
    /// what terraform reads), else the HCL's; none at all is `local`.
    package static func effective(config: TerraformConfigFacts.Backend?, record: TerraformConfigFacts.Backend?) -> TerraformConfigFacts.Backend {
        record ?? config ?? TerraformConfigFacts.Backend(type: "local")
    }

    /// Whether the HCL's backend and the init record's disagree on what
    /// both say: plans refuse then (4.11, stage 1d); the chip says so now.
    package static func changedSinceInit(config: TerraformConfigFacts.Backend?, record: TerraformConfigFacts.Backend?) -> Bool {
        guard let config, let record else { return false }
        if config.type != record.type { return true }
        for (key, value) in config.settings where key != "use_lockfile" {
            if let recorded = record.settings[key], recorded != value { return true }
        }
        return false
    }
}
