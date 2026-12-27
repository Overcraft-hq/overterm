import Foundation

/// What a folder's Terraform files say, read without running Terraform and
/// without credentials (analysis 4.11, 4.12, 5.1): its backend or `cloud`
/// block, `required_version` and `required_providers`, its providers'
/// literal `profile`, `role_arn`, `project` and `subscription_id`, the
/// types it declares, whether anything runs a command (`provisioner`,
/// `local_command`, `external`), the states it reads
/// (`terraform_remote_state`), its modules' sources, and the AWS account
/// IDs any ARN in it names. Pure, over the texts it is given; only literal
/// values are read, never an expression evaluated.
package struct TerraformConfigFacts: Equatable, Sendable {
    /// The backend's keys Overterm reads (4.11): the location keys and the
    /// production signals, nothing else. `password`, `access_key`,
    /// `secret_key`, `token`, `*_pem` are never decoded. Never
    /// `Secrets.isSecret` here: its match on `KEY` would hide the S3 `key`.
    package static let backendKeys: Set<String> = [
        "bucket", "key", "prefix", "region", "profile", "role_arn", "organization", "address", "endpoint", "path", "workspace_dir", "workspace_key_prefix",
        "use_lockfile", "dynamodb_table", "storage_account_name", "container_name", "secret_suffix", "hostname", "namespace", "schema_name",
        "config_context",
    ]

    /// A backend key's value as it is kept: an `address` (http's, and any
    /// URL) or an `endpoint` (S3's, another store's than AWS') loses its userinfo, query and fragment at decode —
    /// `https://ci:glpat-…@gitlab.example/…/state/prod?token=…` is kept as
    /// `https://gitlab.example/…/state/prod` (4.11: host and path; 5.6
    /// rule 11: a credential is never decoded). Nil drops the key.
    package static func kept(_ key: String, _ value: String) -> String? {
        guard key == "address" || key == "endpoint" else { return value }
        return addressWithoutCredentials(value)
    }

    /// `scheme://host[:port]/path`, whatever userinfo, query or fragment it had.
    package static func addressWithoutCredentials(_ raw: String) -> String? {
        let text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return nil }
        var scheme = ""
        var rest = Substring(text)
        if let separator = text.range(of: "://") {
            scheme = String(text[..<separator.upperBound])
            rest = text[separator.upperBound...]
        }
        if let end = rest.firstIndex(where: { "?#".contains($0) }) { rest = rest[..<end] }
        let authority = rest.prefix { $0 != "/" }
        let path = rest.dropFirst(authority.count)
        // The whole userinfo, up to the authority's last `@`: a token may have no `:`.
        let host = authority.lastIndex(of: "@").map { authority[authority.index(after: $0)...] } ?? authority
        let kept = scheme + host + path
        return kept.isEmpty ? nil : kept
    }

    /// S3's own of `endpoints = { s3 = "…" }`, what `endpoint` is called
    /// since Terraform 1.6: the one the state is behind. `text`: from that
    /// attribute on, or anything around it. Literal only.
    private static func endpoint(in text: String) -> String? {
        let range = NSRange(text.startIndex..., in: text)
        guard let object = endpointsPattern.firstMatch(in: text, range: range).flatMap({ Range($0.range(at: 1), in: text) }) else { return nil }
        let body = String(text[object])
        guard let match = endpointPattern.firstMatch(in: body, range: NSRange(body.startIndex..., in: body)), let value = Range(match.range(at: 1), in: body)
        else { return nil }
        return kept("endpoint", String(body[value]))
    }

    private static let endpointsPattern = try! NSRegularExpression(pattern: #"\bendpoints\s*=\s*\{([^{}]*)\}"#)
    /// At the start of a line or after another one: never in a comment.
    private static let endpointPattern = try! NSRegularExpression(
        pattern: ##"^(?!\s*//)[^#\n]*?(?<![\w/])"?s3"?\s*[=:]\s*"([^"$%]*)""##, options: .anchorsMatchLines)

    package struct Backend: Equatable, Sendable {
        /// `s3`, `gcs`, `local`, `http`, `cloud` (a `cloud {}` block), `remote`…
        package var type: String
        /// The allow-listed keys with a literal value.
        package var settings: [String: String] = [:]
        /// `cloud { workspaces { name = … } }`.
        package var workspaceName: String?
        /// `workspaces { prefix = … }` (`remote`), or `tags` (`cloud`): the workspace is chosen.
        package var workspacePrefix: String?
        package var workspaceTags = false
    }

    package struct Provider: Equatable, Sendable {
        /// `aws`, `google`…, its block's label.
        package var name: String
        /// `profile`, `role_arn`, `project`, `subscription_id`, `config_context`, `host` when literal.
        package var settings: [String: String] = [:]
    }

    package struct RemoteState: Equatable, Sendable {
        package var backend: String?
        /// A local one's `path`, when literal.
        package var path: String?
        /// Its `config`'s allow-listed keys with a literal value
        /// (`backendKeys`, as a backend's): which state it reads (TF-N4).
        package var settings: [String: String] = [:]

        package init(backend: String? = nil, path: String? = nil, settings: [String: String] = [:]) {
            self.backend = backend
            self.path = path
            self.settings = settings
        }
    }

    package var backend: Backend?
    package var requiredVersion: String?
    /// `required_providers`' names and sources (`aws: hashicorp/aws`).
    package var requiredProviders: [String: String] = [:]
    package var providers: [Provider] = []
    /// `resource` types, and `data.T`, `ephemeral.T`, `action.T`, `list.T`.
    package var types: Set<String> = []
    package var hasProvisioner = false
    package var remoteStates: [RemoteState] = []
    /// Each `module` block's literal `source`, no credential in it (`withoutCredentials`).
    package var moduleSources: [String] = []
    /// A module source's literal `version`, when it has one (init's fetch list, 4.13).
    package var moduleVersions: [String: String] = [:]
    /// AWS account IDs from `arn:aws:…::<12 digits>:` anywhere in the text.
    package var accountIDs: Set<String> = []
    /// Any top-level block at all.
    package var hasBlocks = false

    package init(
        backend: Backend? = nil, requiredVersion: String? = nil, requiredProviders: [String: String] = [:], providers: [Provider] = [], types: Set<String> = [], hasProvisioner: Bool = false,
        remoteStates: [RemoteState] = [], moduleSources: [String] = [], moduleVersions: [String: String] = [:], accountIDs: Set<String> = [], hasBlocks: Bool = false
    ) {
        self.backend = backend
        self.requiredVersion = requiredVersion
        self.requiredProviders = requiredProviders
        self.providers = providers
        self.types = types
        self.hasProvisioner = hasProvisioner
        self.remoteStates = remoteStates
        self.moduleSources = moduleSources
        self.moduleVersions = moduleVersions
        self.accountIDs = accountIDs
        self.hasBlocks = hasBlocks
    }

    /// The provider settings read; anything else in a provider block is not.
    package static let providerKeys: Set<String> = ["profile", "role_arn", "project", "subscription_id", "config_context", "host", "region"]

    package static func read(_ texts: [String]) -> TerraformConfigFacts { read(texts.map { ("", $0) }) }

    /// A folder's files as Terraform reads them: `override.tf` and
    /// `*_override.tf` after all others, their backend and their version in
    /// place of the others'.
    package static func read(_ files: [(name: String, text: String)]) -> TerraformConfigFacts {
        var facts = TerraformConfigFacts()
        for file in files where !isOverride(file.name) { facts.add(file.text) }
        for file in files where isOverride(file.name) {
            let before = facts.requiredVersion
            facts.requiredVersion = nil
            facts.add(file.text)
            facts.requiredVersion = facts.requiredVersion ?? before
        }
        return facts
    }

    /// A module's source as it may be shown: who signs in to it left out,
    /// and of its query only what says a version — git's takes a key
    /// there, S3's a secret.
    package static func withoutCredentials(_ source: String) -> String {
        let halves = GitRemoteURL.withoutUserinfo(source).split(separator: "?", maxSplits: 1, omittingEmptySubsequences: false)
        guard halves.count == 2 else { return String(halves[0]) }
        let query = halves[1].split(separator: "&", omittingEmptySubsequences: false).map { pair -> String in
            guard let equals = pair.firstIndex(of: "="), !shownInQuery.contains(String(pair[..<equals])) else { return String(pair) }
            return pair[...equals] + Secrets.mask(String(pair[pair.index(after: equals)...]))
        }
        return halves[0] + "?" + query.joined(separator: "&")
    }

    private static let shownInQuery: Set<String> = ["archive", "checksum", "depth", "ref", "rev", "version"]

    package static func isOverride(_ name: String) -> Bool {
        let stem = (name as NSString).deletingPathExtension
        return stem == "override" || stem.hasSuffix("_override")
    }

    private static let accountPattern = try! NSRegularExpression(pattern: #"arn:aws[a-z-]*:[a-z0-9-]+:[a-z0-9-]*:(\d{12}):"#)
    private static let requiredProviderPattern = try! NSRegularExpression(
        pattern: #"([A-Za-z_][A-Za-z0-9_-]*)\s*=\s*\{[^{}]*?source\s*=\s*"([^"]+)""#)
    /// `name = "literal"` anywhere in a block's body: a literal only (no
    /// `${`, `%{` or reference).
    private static let literalPattern = try! NSRegularExpression(pattern: #"\b([a-z_]+)\s*=\s*"([^"$%]*)""#)
    private static let pathPattern = try! NSRegularExpression(pattern: #"\bpath\s*=\s*"([^"$%]*)""#)

    package mutating func add(_ text: String) {
        let scanned = TerraformBlocks.scan(text)
        if !scanned.blocks.isEmpty { hasBlocks = true }
        for block in scanned.blocks {
            switch block.type {
            case "terraform":
                readTerraformBlock(block, in: text)
            case "provider":
                guard let name = block.labels.first else { continue }
                var provider = Provider(name: name)
                for attribute in block.attributes where Self.providerKeys.contains(attribute.name) {
                    if let value = attribute.value { provider.settings[attribute.name] = value }
                }
                // `assume_role { role_arn = … }`.
                for nested in TerraformBlocks.nested(in: block, of: text).blocks where nested.type == "assume_role" {
                    if let arn = nested.attributes.first(where: { $0.name == "role_arn" })?.value { provider.settings["role_arn"] = arn }
                }
                providers.append(provider)
            case "resource":
                guard let type = block.labels.first else { continue }
                types.insert(type)
                if TerraformBlocks.nested(in: block, of: text).blocks.contains(where: { $0.type == "provisioner" }) { hasProvisioner = true }
            case "data", "ephemeral", "action", "list":
                guard let type = block.labels.first else { continue }
                types.insert("\(block.type).\(type)")
                if block.type == "data", type == "terraform_remote_state" {
                    var state = RemoteState(backend: block.attributes.first { $0.name == "backend" }?.value)
                    if let body = TerraformBlocks.body(of: block, in: text)?.text,
                        let match = Self.pathPattern.firstMatch(in: body, range: NSRange(body.startIndex..., in: body)),
                        let range = Range(match.range(at: 1), in: body)
                    {
                        state.path = String(body[range])
                    }
                    if let body = TerraformBlocks.body(of: block, in: text)?.text {
                        for match in Self.literalPattern.matches(in: body, range: NSRange(body.startIndex..., in: body)) {
                            guard let key = Range(match.range(at: 1), in: body).map({ String(body[$0]) }), key != "path", Self.backendKeys.contains(key),
                                let value = Range(match.range(at: 2), in: body).map({ String(body[$0]) }), state.settings[key] == nil,
                                let kept = Self.kept(key, value)
                            else { continue }
                            state.settings[key] = kept
                        }
                        if state.backend == "s3", let endpoint = Self.endpoint(in: body) { state.settings["endpoint"] = endpoint }
                    }
                    remoteStates.append(state)
                }
            case "module":
                if let source = (block.attributes.first { $0.name == "source" }?.value).map(Self.withoutCredentials) {
                    moduleSources.append(source)
                    if let version = block.attributes.first(where: { $0.name == "version" })?.value { moduleVersions[source] = version }
                }
            default:
                break
            }
        }
        let range = NSRange(text.startIndex..., in: text)
        for match in Self.accountPattern.matches(in: text, range: range) {
            if let id = Range(match.range(at: 1), in: text) { accountIDs.insert(String(text[id])) }
        }
    }

    private mutating func readTerraformBlock(_ block: TerraformBlocks.Block, in text: String) {
        if let version = block.attributes.first(where: { $0.name == "required_version" })?.value {
            // Each file's holds: Terraform wants them all.
            requiredVersion = [requiredVersion, version].compactMap { $0 }.joined(separator: ", ")
        }
        guard let body = TerraformBlocks.body(of: block, in: text) else { return }
        let inner = TerraformBlocks.scan(body.text)
        for nested in inner.blocks {
            switch nested.type {
            case "backend":
                guard let type = nested.labels.first else { continue }
                var backend = Backend(type: type)
                for attribute in nested.attributes where Self.backendKeys.contains(attribute.name) {
                    if let value = attribute.value.flatMap({ Self.kept(attribute.name, $0) }) { backend.settings[attribute.name] = value }
                }
                if type == "s3", let own = TerraformBlocks.body(of: nested, in: body.text)?.text, let endpoint = Self.endpoint(in: own) {
                    backend.settings["endpoint"] = endpoint
                }
                self.backend = backend
            case "cloud":
                var backend = Backend(type: "cloud")
                for attribute in nested.attributes where Self.backendKeys.contains(attribute.name) {
                    if let value = attribute.value.flatMap({ Self.kept(attribute.name, $0) }) { backend.settings[attribute.name] = value }
                }
                for workspaces in TerraformBlocks.nested(in: nested, of: body.text).blocks where workspaces.type == "workspaces" {
                    backend.workspaceName = workspaces.attributes.first { $0.name == "name" }?.value
                    backend.workspacePrefix = workspaces.attributes.first { $0.name == "prefix" }?.value
                    backend.workspaceTags = workspaces.attributes.contains { $0.name == "tags" }
                }
                self.backend = backend
            case "required_providers":
                guard let providers = TerraformBlocks.body(of: nested, in: body.text)?.text else { continue }
                let range = NSRange(providers.startIndex..., in: providers)
                for match in Self.requiredProviderPattern.matches(in: providers, range: range) {
                    guard let name = Range(match.range(at: 1), in: providers), let source = Range(match.range(at: 2), in: providers) else { continue }
                    requiredProviders[String(providers[name])] = String(providers[source])
                }
            default:
                break
            }
        }
        // `remote` backends keep their workspaces in a nested block too.
        if let backend, backend.type == "remote" {
            for nested in inner.blocks where nested.type == "backend" {
                for workspaces in TerraformBlocks.nested(in: nested, of: body.text).blocks where workspaces.type == "workspaces" {
                    self.backend?.workspaceName = workspaces.attributes.first { $0.name == "name" }?.value
                    self.backend?.workspacePrefix = workspaces.attributes.first { $0.name == "prefix" }?.value
                }
            }
        }
    }

    /// The providers the configuration names: `required_providers`' local
    /// names and the prefix of every type it declares (`aws_s3_bucket` →
    /// `aws`; `terraform_data` is the builtin `terraform`).
    package var providerNames: Set<String> {
        var names = Set(requiredProviders.keys).union(providers.map(\.name))
        for type in types {
            let bare = type.split(separator: ".").last.map(String.init) ?? type
            if let prefix = bare.split(separator: "_").first { names.insert(String(prefix)) }
        }
        return names
    }
}

/// `.terraform.lock.hcl`'s providers: `registry.terraform.io/hashicorp/random`. Pure.
package enum TerraformLockFile {
    package struct Provider: Equatable, Hashable, Sendable {
        package var host: String
        package var namespace: String
        package var type: String

        package init?(_ address: String) {
            let parts = address.split(separator: "/").map(String.init)
            guard parts.count == 3 else { return nil }
            host = parts[0].lowercased()
            namespace = parts[1].lowercased()
            type = parts[2].lowercased()
        }
    }

    /// Each provider's address and locked version, as the file says them.
    package static func versions(in text: String) -> [(address: String, version: String)] {
        guard let pattern = try? NSRegularExpression(pattern: #"provider\s+"([^"]{1,200})"\s*\{[^}]*?\bversion\s*=\s*"([^"]{1,60})""#) else { return [] }
        let string = text as NSString
        return pattern.matches(in: text, range: NSRange(location: 0, length: string.length)).prefix(500).map {
            (string.substring(with: $0.range(at: 1)), string.substring(with: $0.range(at: 2)))
        }
    }

    package static func providers(in text: String) -> [Provider] {
        TerraformBlocks.scan(text).blocks.filter { $0.type == "provider" }.compactMap { $0.labels.first.flatMap(Provider.init) }
    }
}

/// `.terraform/terraform.tfstate`: the record `init` keeps of the backend.
/// It holds the backend's whole configuration — `-backend-config=password=…`
/// included, in clear (spike 4) — so only the type and the allow-listed
/// keys are decoded (`TerraformConfigFacts.backendKeys`); everything else
/// is dropped unread. Pure.
package enum TerraformInitRecord {
    package static func backend(from data: Data) -> TerraformConfigFacts.Backend? {
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
            let backend = object["backend"] as? [String: Any], let type = backend["type"] as? String, !type.isEmpty
        else { return nil }
        var result = TerraformConfigFacts.Backend(type: type)
        let config = backend["config"] as? [String: Any] ?? [:]
        for key in TerraformConfigFacts.backendKeys {
            switch config[key] {
            case let value as String where !value.isEmpty: result.settings[key] = TerraformConfigFacts.kept(key, value)
            case let value as Bool: result.settings[key] = value ? "true" : "false"
            default: break
            }
        }
        let endpoints = config["endpoints"] as? [String: Any] ?? (config["endpoints"] as? [[String: Any]])?.first
        if type == "s3", let endpoint = endpoints?["s3"] as? String, !endpoint.isEmpty { result.settings["endpoint"] = TerraformConfigFacts.kept("endpoint", endpoint) }
        if let workspaces = config["workspaces"] as? [String: Any] {
            result.workspaceName = (workspaces["name"] as? String).flatMap { $0.isEmpty ? nil : $0 }
            result.workspacePrefix = (workspaces["prefix"] as? String).flatMap { $0.isEmpty ? nil : $0 }
            result.workspaceTags = workspaces["tags"] != nil && !(workspaces["tags"] is NSNull)
        }
        return result
    }
}

/// The folders `init` installed modules into, from
/// `.terraform/modules/modules.json`: each module's `Dir`, relative to the
/// root. Pure.
package enum TerraformModulesManifest {
    package static func directories(from data: Data) -> [String] {
        entries(from: data).map(\.dir)
    }

    /// Each module call's key — `globex_worker`, a nested one's
    /// `globex_app.globex_worker` — and its folder, relative to the root.
    package static func entries(from data: Data) -> [(key: String, dir: String)] {
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any], let modules = object["Modules"] as? [[String: Any]]
        else { return [] }
        return modules.compactMap { module in
            guard let key = module["Key"] as? String, let dir = module["Dir"] as? String, !key.isEmpty, !dir.isEmpty, dir != "." else { return nil }
            return (key, dir)
        }
    }

    /// The address prefix of a module key: `module.a.module.b`.
    package static func addressPrefix(_ key: String) -> String {
        key.split(separator: ".").map { "module.\($0)" }.joined(separator: ".")
    }
}
