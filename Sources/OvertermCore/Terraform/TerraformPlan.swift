import Foundation

/// A value of a plan, masked at decode (analysis 5.6 rule 2): what
/// Terraform marks sensitive is `.sensitive` — the value itself never
/// reaches the model — and what isn't known until apply is `.unknown`.
/// Pure.
package indirect enum TerraformValue: Equatable, Sendable {
    case null
    case bool(Bool)
    case number(String)
    case string(String)
    case list([TerraformValue])
    case object([String: TerraformValue])
    case sensitive
    case unknown

    /// One line of it, strings cut at `cut` characters: what an agent and
    /// a row read. A sensitive value is `(sensitive)`, never its length.
    package func said(cut: Int = 200, depth: Int = 0) -> String {
        switch self {
        case .null: return "null"
        case .bool(let value): return value ? "true" : "false"
        case .number(let value): return value
        case .string(let value): return "\"" + TerraformPlanText.cut(TerraformPlanText.escaped(value), to: cut) + "\""
        case .sensitive: return "(sensitive)"
        case .unknown: return "(known after apply)"
        case .list(let items):
            guard depth < 3 else { return "[…]" }
            let shown = items.prefix(8).map { $0.said(cut: cut, depth: depth + 1) }
            return "[" + shown.joined(separator: ", ") + (items.count > 8 ? ", … \(items.count - 8) more" : "") + "]"
        case .object(let fields):
            guard depth < 3 else { return "{…}" }
            let keys = fields.keys.sorted()
            let shown = keys.prefix(8).map { "\($0) = \(fields[$0]!.said(cut: cut, depth: depth + 1))" }
            return "{" + shown.joined(separator: ", ") + (keys.count > 8 ? ", … \(keys.count - 8) more" : "") + "}"
        }
    }
}

/// The attribute names whose values are secret though no provider marked
/// them (analysis 5.6 rule 4): narrower than `Secrets.isSecret`, whose
/// substring match on `KEY`, `AUTH`, `SESSION`, `TOKEN` would hide
/// `key_name`, `public_key`, `kms_key_id`, `ssh_keys`, `session_name` and
/// `auth_mode` — exactly what a reviewer must see change. Pure.
package enum TerraformSecretNames {
    package static let names: Set<String> = [
        "password", "passphrase", "secret", "token", "private_key", "secret_key", "access_key", "api_key", "connection_string",
    ]

    /// `name`'s words end with one of these: `ssh_private_key`,
    /// `administratorLoginPassword`, `tls_pem` (a certificate alone in a
    /// `pem` is none).
    package static func isSecret(_ name: String) -> Bool {
        let name = words(name)
        return names.contains { name == $0 || name.hasSuffix("_" + $0) } || name.hasSuffix("_pem")
    }

    /// `administratorLoginPassword` and `api-key` as `administrator_login_password` and `api_key`.
    private static func words(_ name: String) -> String {
        var out = String.UnicodeScalarView()
        var last: Unicode.Scalar?
        for scalar in name.unicodeScalars {
            let isCapital = scalar.properties.isUppercase
            if isCapital, let last, last.properties.isLowercase || last.properties.numericType != nil { out.append("_") }
            out.append(scalar == "-" || scalar == "." || scalar == " " ? "_" : scalar)
            last = scalar
        }
        return String(out).lowercased()
    }

    /// What goes to an agent: also `Secrets.isSecret`'s broad match, where
    /// hiding too much costs little (`private_key_id`, `session_key`).
    package static func forAgents(_ name: String) -> Bool { isSecret(name) || Secrets.isSecret(name) }
}

/// A plan's JSON (`terraform show -json <plan>`), decoded through an
/// allow-list (analysis 5.6 rule 1): what is kept is named below, and
/// everything else — `variables`' values, `planned_values`, `prior_state`'s
/// values, `configuration`'s `constant_value`s, `relevant_attributes`, a
/// check's problems, any key a later Terraform adds — is dropped as it is
/// read, so a new field can't leak by default. Every kept value is masked
/// by Terraform's `*_sensitive` mirrors, then by `TerraformSecretNames`,
/// and every kept string goes through `scrub` (`Secrets`' rules). The raw
/// data is not kept. Pure.
package struct TerraformPlan: Equatable, Sendable {
    package enum Action: String, Sendable, CaseIterable {
        case create, update, delete, replace, read, noop, forget
        /// One a later Terraform has: what it does isn't known, so it is
        /// among the risky ones, and the plan only partly understood.
        case unknown

        package var isRisky: Bool { [.replace, .delete, .forget, .unknown].contains(self) }
    }

    package struct ResourceChange: Equatable, Sendable {
        package var address: String
        package var previousAddress: String?
        package var module: String?
        package var mode: String
        package var type: String
        package var name: String
        package var index: String?
        package var provider: String
        /// Terraform's `actions`, as it wrote them.
        package var actions: [String]
        package var reason: String?
        /// `replace_paths`, each a path of names and indexes.
        package var replacePaths: [[String]]
        package var importingID: String?
        package var before: TerraformValue?
        package var after: TerraformValue?
        /// The attribute paths whose values differ — read from the raw
        /// values before they were masked, kept as paths only.
        package var changedPaths: [String]
        /// The key of a deposed object, what a `create_before_destroy` left:
        /// it shares its address with the resource itself.
        package var deposed: String? = nil

        package var action: Action {
            switch Set(actions) {
            case ["create"]: .create
            case ["update"]: .update
            case ["delete"]: .delete
            case ["delete", "create"]: .replace
            case ["read"]: .read
            case ["forget"]: .forget
            case ["create", "forget"]: .replace
            case ["no-op"]: .noop
            default: .unknown
            }
        }

        /// Destroy first (`["delete", "create"]`) or create first.
        package var createsFirst: Bool { actions == ["create", "delete"] }
        /// A replace that leaves the old one in the cloud, out of state.
        package var forgetsOld: Bool { Set(actions) == ["create", "forget"] }
        package var isMove: Bool { previousAddress != nil && previousAddress != address }
        package var isImport: Bool { importingID != nil }
        /// Replace, delete, forget, and what isn't known: first, red (6.3).
        package var isRisky: Bool { action.isRisky }

        /// The rows folded into one ×N (2.2): same type, same actions, same
        /// paths changed and forcing, the index aside.
        package var foldKey: String {
            let forcing = replacePaths.map { $0.joined(separator: ".") }
            return [
                index == nil ? address : TerraformPlanText.withoutLastKey(address), actions.joined(separator: ","), changedPaths.joined(separator: ","),
                forcing.joined(separator: ","),
            ].joined(separator: "\u{0}")
        }
    }

    package struct OutputChange: Equatable, Sendable {
        package var name: String
        package var actions: [String]
        package var sensitive: Bool
        /// Its value after, only when neither mirror marks it.
        package var after: TerraformValue?
        /// Its value before (TF-G10), decoded through the same mirrors
        /// and masks as `after`: only when neither mirror marks it.
        package var before: TerraformValue? = nil

        /// Whether the plan changes it: not a no-op.
        package var changes: Bool { !actions.isEmpty && actions != ["no-op"] }
    }

    package struct Variable: Equatable, Sendable {
        package var name: String
        package var sensitive: Bool
        package var ephemeral: Bool
    }

    package struct ActionInvocation: Equatable, Sendable {
        package var address: String
        package var type: String
        package var trigger: String?
        /// Its configuration, masked by `config_sensitive`.
        package var config: TerraformValue?
    }

    package struct Check: Equatable, Sendable {
        package var address: String
        package var status: String
    }

    package enum DecodeError: Error, Equatable, CustomStringConvertible {
        case notJSON
        case unknownFormat(String)
        /// A part of the plan that isn't what Terraform writes there: a
        /// plan that destroys must never read as one without changes.
        case unreadable(String)

        package var description: String {
            switch self {
            case .unreadable(let part): "a plan whose \(part) Overterm can't read: look at it in a terminal"
            case .notJSON: "not a plan's JSON"
            case .unknownFormat(let version): "a plan format Overterm doesn't read (format_version \(version))"
            }
        }
    }

    package var formatVersion: String
    package var terraformVersion: String?
    package var applyable: Bool
    package var complete: Bool
    package var errored: Bool
    package var timestamp: String?
    package var resourceChanges: [ResourceChange] = []
    package var drift: [ResourceChange] = []
    package var outputs: [OutputChange] = []
    package var variables: [Variable] = []
    package var actions: [ActionInvocation] = []
    package var checks: [Check] = []
    /// `prior_state`'s `terraform_version`: none on an empty workspace (spike 16).
    package var priorStateVersion: String?
    package var hasPriorState = false
    /// What each resource's attributes read, by address then attribute,
    /// from `configuration` (only `references`, never a `constant_value`):
    /// the first links of a cause chain (3.1).
    package var references: [String: [String: [String]]] = [:]
    /// What each root output's expression reads, by output name (TF-N4:
    /// "used by"), from `configuration` too.
    package var outputReferences: [String: [String]] = [:]
    /// Top-level keys this decoder doesn't know (4.15): the plan is only
    /// partly understood.
    package var unknownKeys: [String] = []

    package var partlyUnderstood: Bool { !unknownKeys.isEmpty }

    /// The top-level keys read (or knowingly dropped).
    package static let knownKeys: Set<String> = [
        "format_version", "terraform_version", "variables", "planned_values", "resource_drift", "resource_changes", "output_changes", "prior_state",
        "configuration", "relevant_attributes", "checks", "timestamp", "applyable", "complete", "errored", "action_invocations", "deferred_changes",
        "deferred_action_invocations",
    ]

    /// Bounds: a plan is an agent's or a cloud's, of any size.
    package static let maxResources = 20_000
    package static let maxDepth = 32
    package static let maxItems = 2_000

    // MARK: Decode

    /// `secretName`: the attribute names masked though unmarked —
    /// `TerraformSecretNames` for the person's view, `forAgents` for what
    /// an agent reads (5.6 rule 4).
    package static func decode(_ data: Data, scrub: (String) -> String, secretName: (String) -> Bool = TerraformSecretNames.isSecret) throws -> TerraformPlan {
        guard let object = try? JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed]) as? [String: Any] else { throw DecodeError.notJSON }
        return try decode(object, scrub: scrub, secretName: secretName)
    }

    /// `secrets`: the plan's sensitive values when the caller read them
    /// already (`TerraformValueMask`, an apply's); else read here.
    package static func decode(
        _ object: [String: Any], scrub: (String) -> String, secretName: (String) -> Bool = TerraformSecretNames.isSecret,
        secrets known: TerraformSensitiveValues? = nil
    ) throws -> TerraformPlan {
        let format = object["format_version"] as? String ?? ""
        guard format.split(separator: ".").first == "1" else { throw DecodeError.unknownFormat(format.isEmpty ? "none" : format) }
        // A value Terraform marks sensitive anywhere in the plan is masked
        // everywhere it appears: a sensitive variable's value copied into
        // an attribute nothing marks (`terraform_data`'s `output` keeps
        // its `input` unmarked in state) is still that value.
        // Redacted before `scrub`: a secret the scrubber altered would no
        // longer be found. A leaf equal to one is masked whole, whatever
        // its length or type; only a longer one is hunted inside strings.
        let secrets = known ?? TerraformSensitiveValues(sensitiveValues(in: object))
        return try withoutActuallyEscaping(scrub) { given in
            // Keys and short values repeat across a plan's resources (every
            // `tags`, `input`, `label0`): each is scrubbed once.
            var redacted: [String: String] = [:]
            var plain: [String: TerraformValue] = [:]
            var kept = 0
            let scrub: (String) -> String = { bridged in
                var text = bridged
                text.makeContiguousUTF8()
                if let known = redacted[text] { return known }
                let done = secrets.isEmpty ? given(text) : given(secrets.redact(text))
                if redacted.count < memoEntries, kept < memoBytes {
                    redacted[text] = done
                    kept += text.utf8.count
                }
                return done
            }
            // A value's string, once per distinct string: masked whole when
            // it is, or holds, a sensitive value; else scrubbed.
            let leaf: (String) -> TerraformValue = { bridged in
                var text = bridged
                text.makeContiguousUTF8()
                if let known = plain[text] { return known }
                let done: TerraformValue = secrets.isSecret(text) ? .sensitive : .string(given(text))
                if plain.count < memoEntries, kept < memoBytes {
                    plain[text] = done
                    kept += text.utf8.count
                }
                return done
            }
            return try decodeMasked(object, format: format, scrub: scrub, leaf: leaf, secrets: secrets, secretName: secretName)
        }
    }

    /// What `decode` remembers of `scrub`'s answers: this many strings,
    /// this many bytes of them.
    package static let memoEntries = 100_000
    package static let memoBytes = 16 << 20

    private static func decodeMasked(
        _ object: [String: Any], format: String, scrub: (String) -> String, leaf: (String) -> TerraformValue, secrets: TerraformSensitiveValues,
        secretName: (String) -> Bool
    ) throws -> TerraformPlan {
        var plan = TerraformPlan(
            formatVersion: format, terraformVersion: (object["terraform_version"] as? String).map(scrub), applyable: object["applyable"] as? Bool ?? false,
            complete: object["complete"] as? Bool ?? true, errored: object["errored"] as? Bool ?? false,
            timestamp: (object["timestamp"] as? String).map(scrub))
        plan.unknownKeys = object.keys.filter { !knownKeys.contains($0) }.sorted().map(scrub)
        for (key, kept) in [("resource_changes", \TerraformPlan.resourceChanges), ("resource_drift", \TerraformPlan.drift)] {
            let changes = try entries(key, in: object)
            // Its actions are what a change is: without them nothing is known of it.
            for entry in changes where !(((entry["change"] as? [String: Any])?["actions"] as? [Any])?.allSatisfy { $0 is String } ?? false) {
                throw DecodeError.unreadable(key)
            }
            plan[keyPath: kept] = changes.prefix(maxResources).map { change($0, scrub: scrub, leaf: leaf, secrets: secrets, secretName: secretName) }
            if changes.count > maxResources { plan.unknownKeys.append("\(key) past the first \(maxResources)") }
            let unknown = plan[keyPath: kept].filter { $0.action == .unknown }.map { $0.actions.isEmpty ? "none" : $0.actions.joined(separator: ", ") }
            plan.unknownKeys += Set(unknown).sorted().prefix(5).map { "the action “\(TerraformPlanText.cut(TerraformPlanText.escaped(scrub($0)), to: 60))” in \(key)" }
        }
        if let given = object["output_changes"], !(given is NSNull) {
            guard let outputs = given as? [String: [String: Any]] else { throw DecodeError.unreadable("output_changes") }
            plan.outputs = outputs.keys.sorted().map { name in
                let change = outputs[name] ?? [:]
                let sensitive = isMarked(change["before_sensitive"]) || isMarked(change["after_sensitive"])
                return OutputChange(
                    name: scrub(name), actions: strings(change["actions"]), sensitive: sensitive,
                    after: sensitive
                        ? nil
                        : value(
                            change["after"], sensitive: change["after_sensitive"], unknown: change["after_unknown"], name: name, scrub: scrub, leaf: leaf,
                            secrets: secrets, secretName: secretName),
                    before: sensitive
                        ? nil
                        : value(change["before"], sensitive: change["before_sensitive"], name: name, scrub: scrub, leaf: leaf, secrets: secrets, secretName: secretName))
            }
        }
        if let prior = object["prior_state"] as? [String: Any] {
            plan.hasPriorState = true
            plan.priorStateVersion = (prior["terraform_version"] as? String).map(scrub)
        }
        if let configuration = object["configuration"] as? [String: Any], let root = configuration["root_module"] as? [String: Any] {
            if let variables = root["variables"] as? [String: Any] {
                plan.variables = variables.keys.sorted().map { name in
                    let variable = variables[name] as? [String: Any] ?? [:]
                    return Variable(name: scrub(name), sensitive: variable["sensitive"] as? Bool ?? false, ephemeral: variable["ephemeral"] as? Bool ?? false)
                }
            }
            collectReferences(root, module: nil, into: &plan.references, scrub: scrub, depth: 0)
            for (name, output) in (root["outputs"] as? [String: Any] ?? [:]).prefix(maxItems) {
                guard let refs = ((output as? [String: Any])?["expression"] as? [String: Any])?["references"] as? [String], !refs.isEmpty else { continue }
                plan.outputReferences[scrub(name)] = refs.prefix(20).map(scrub)
            }
        }
        let invocations = try entries("action_invocations", in: object)
        if invocations.count > maxItems { plan.unknownKeys.append("action_invocations past the first \(maxItems)") }
        plan.actions = invocations.prefix(maxItems).map { invocation in
            let trigger = (invocation["lifecycle_action_trigger"] as? [String: Any]).map { trigger in
                [trigger["action_trigger_event"] as? String, (trigger["triggering_resource_address"] as? String).map { "of " + $0 }].compactMap { $0 }
                    .joined(separator: " ")
            }
            return ActionInvocation(
                address: scrub(invocation["address"] as? String ?? "?"), type: scrub(invocation["type"] as? String ?? "?"), trigger: trigger.map(scrub),
                config: value(
                    invocation["config_values"], sensitive: invocation["config_sensitive"], unknown: invocation["config_unknown"], scrub: scrub, leaf: leaf,
                    secrets: secrets, secretName: secretName))
        }
        plan.checks = (object["checks"] as? [[String: Any]] ?? []).prefix(maxItems).compactMap { check in
            let address = (check["address"] as? [String: Any])?["to_display"] as? String
            guard let address, let status = check["status"] as? String else { return nil }
            return Check(address: scrub(address), status: scrub(status))
        }
        return plan
    }

    /// `key`'s entries; none where the plan has no such part. One that isn't
    /// an object means the list isn't what it is read as.
    private static func entries(_ key: String, in object: [String: Any]) throws -> [[String: Any]] {
        guard let given = object[key], !(given is NSNull) else { return [] }
        guard let entries = given as? [[String: Any]] else { throw DecodeError.unreadable(key) }
        return entries
    }

    private static func change(
        _ object: [String: Any], scrub: (String) -> String, leaf: (String) -> TerraformValue, secrets: TerraformSensitiveValues, secretName: (String) -> Bool
    ) -> ResourceChange {
        let change = object["change"] as? [String: Any] ?? [:]
        let index: String? = {
            switch object["index"] {
            case let number as NSNumber: return number.stringValue
            case let string as String: return "\"" + scrub(string) + "\""
            default: return nil
            }
        }()
        let replacePaths = (change["replace_paths"] as? [[Any]] ?? []).prefix(maxItems).map { path in
            path.map { step -> String in
                if let number = step as? NSNumber { return number.stringValue }
                return scrub(step as? String ?? "?")
            }
        }
        var changed: [String] = []
        differences(
            change["before"], change["after"], marks: (change["before_sensitive"], change["after_sensitive"]), unknown: change["after_unknown"], path: "",
            into: &changed, depth: 0)
        return ResourceChange(
            address: scrub(object["address"] as? String ?? "?"), previousAddress: (object["previous_address"] as? String).map(scrub),
            module: (object["module_address"] as? String).map(scrub), mode: object["mode"] as? String ?? "managed", type: scrub(object["type"] as? String ?? "?"),
            name: scrub(object["name"] as? String ?? "?"), index: index, provider: scrub(object["provider_name"] as? String ?? "?"),
            actions: strings(change["actions"]), reason: (object["action_reason"] as? String).map(scrub), replacePaths: Array(replacePaths),
            importingID: (change["importing"] as? [String: Any]).map { importing in
                if let id = importing["id"] as? String, !id.isEmpty { return scrub(id) }
                // By its identity, an object, where it has no text for one.
                let identity = value(importing["identity"], sensitive: nil, scrub: scrub, leaf: leaf, secrets: secrets, secretName: secretName)
                return identity?.said() ?? "(known after apply)"
            },
            before: value(change["before"], sensitive: change["before_sensitive"], scrub: scrub, leaf: leaf, secrets: secrets, secretName: secretName),
            after: value(
                change["after"], sensitive: change["after_sensitive"], unknown: change["after_unknown"], scrub: scrub, leaf: leaf, secrets: secrets,
                secretName: secretName),
            changedPaths: Array(changed.prefix(200)).map(scrub), deposed: (object["deposed"] as? String).map(scrub))
    }

    private static func strings(_ value: Any?) -> [String] { (value as? [Any] ?? []).compactMap { $0 as? String } }

    /// A mirror that marks the whole value (`true`).
    package static func isMarked(_ mirror: Any?) -> Bool { (mirror as? NSNumber).map { CFGetTypeID($0) == CFBooleanGetTypeID() && $0.boolValue } ?? false }

    /// Whether `mirror` marks all of `raw`: as a whole, or a part of it that
    /// can't be told, the mirror being of another shape than the value — a
    /// map's for a list, a list longer than its value, one below a text.
    package static func marksAll(_ mirror: Any?, of raw: Any?) -> Bool {
        if isMarked(mirror) { return true }
        switch (mirror, raw) {
        case (let marks as [Any], let list as [Any]): return marks.dropFirst(list.count).contains { marksSomething($0) }
        case (is [String: Any], is [String: Any]), (_, nil), (_, is NSNull): return false
        case (is [Any], _), (is [String: Any], _): return marksSomething(mirror)
        default: return false
        }
    }

    private static func marksSomething(_ mirror: Any?, depth: Int = 0) -> Bool {
        guard depth < maxDepth else { return true }
        switch mirror {
        case let marks as [Any]: return marks.contains { marksSomething($0, depth: depth + 1) }
        case let marks as [String: Any]: return marks.values.contains { marksSomething($0, depth: depth + 1) }
        default: return isMarked(mirror)
        }
    }

    /// `raw` masked by its `sensitive` mirror, its `unknown` one, and its
    /// attribute's `name`; nil for an absent value (a delete's `after`).
    /// `leaf`: what scrubs a value's string (`scrub` without the redaction:
    /// a leaf is checked against `secrets` whole first, and masked whole).
    package static func value(
        _ raw: Any?, sensitive: Any?, unknown: Any? = nil, name: String? = nil, scrub: (String) -> String, leaf: (String) -> TerraformValue,
        secrets: TerraformSensitiveValues = .none, secretName: (String) -> Bool = TerraformSecretNames.isSecret
    ) -> TerraformValue? {
        if marksAll(sensitive, of: raw) { return .sensitive }
        if isMarked(unknown) { return .unknown }
        guard let raw, !(raw is NSNull) else { return nil }
        return masked(raw, sensitive: sensitive, unknown: unknown, name: name, scrub: scrub, leaf: leaf, secrets: secrets, secretName: secretName, depth: 0)
    }

    private static func masked(
        _ raw: Any, sensitive: Any?, unknown: Any?, name: String?, scrub: (String) -> String, leaf: (String) -> TerraformValue, secrets: TerraformSensitiveValues,
        secretName: (String) -> Bool, depth: Int
    ) -> TerraformValue {
        if marksAll(sensitive, of: raw) { return .sensitive }
        if isMarked(unknown) { return .unknown }
        guard depth < maxDepth else { return .string("…") }
        switch raw {
        case is NSNull:
            return .null
        case let number as NSNumber:
            if CFGetTypeID(number) == CFBooleanGetTypeID() { return .bool(number.boolValue) }
            // A sensitive number (a PIN, an account) copied where nothing marks it.
            return name.map(secretName) == true || secrets.isSecret(number.stringValue) ? .sensitive : .number(number.stringValue)
        case let string as String:
            if name.map(secretName) == true { return .sensitive }
            // Equal to, or holding, a value marked sensitive elsewhere: the
            // whole leaf is — `leaf` decides, once per distinct string, on
            // native UTF-8 (one bridged from JSONSerialization walks slowly).
            return leaf(string)
        case let list as [Any]:
            let marks = sensitive as? [Any]
            let unknowns = unknown as? [Any]
            return .list(
                list.prefix(maxItems).enumerated().map { index, item in
                    masked(
                        item, sensitive: marks.flatMap { index < $0.count ? $0[index] : nil }, unknown: unknowns.flatMap { index < $0.count ? $0[index] : nil },
                        name: name, scrub: scrub, leaf: leaf, secrets: secrets, secretName: secretName, depth: depth + 1)
                })
        case let object as [String: Any]:
            let marks = sensitive as? [String: Any]
            let unknowns = unknown as? [String: Any]
            var fields: [String: TerraformValue] = [:]
            // A Kubernetes Secret in a manifest: no provider marks its data.
            let isSecret = object["kind"] as? String == "Secret" && object["apiVersion"] is String
            for key in object.keys.sorted().prefix(maxItems) {
                if isSecret, ["data", "stringData"].contains(key), !(object[key] is NSNull) {
                    fields[key] = .sensitive
                    continue
                }
                fields[scrub(key)] = masked(
                    object[key]!, sensitive: marks?[key], unknown: unknowns?[key], name: key, scrub: scrub, leaf: leaf, secrets: secrets, secretName: secretName,
                    depth: depth + 1)
            }
            // Attributes known only after apply have no value in `after`.
            for (key, mark) in unknowns ?? [:] where object[key] == nil && isMarked(mark) { fields[scrub(key)] = .unknown }
            return .object(fields)
        default:
            return .null
        }
    }

    /// The paths where `before` and `after` differ, compared raw — only
    /// the paths are kept. An attribute known after apply counts as changed.
    /// Of one marked sensitive as a whole only its own path: the names in a
    /// sensitive map are as secret as its values.
    private static func differences(_ before: Any?, _ after: Any?, marks: (Any?, Any?), unknown: Any?, path: String, into found: inout [String], depth: Int) {
        guard found.count < 200 else { return }
        if isMarked(unknown) {
            if !path.isEmpty { found.append(path) }
            return
        }
        let isWhole = marksAll(marks.0, of: before) || marksAll(marks.1, of: after)
        if !isWhole, depth < maxDepth, let a = before as? [String: Any], let b = after as? [String: Any] {
            let (first, second) = (marks.0 as? [String: Any], marks.1 as? [String: Any])
            let unknowns = unknown as? [String: Any]
            for key in Set(a.keys).union(b.keys).union(unknowns.map { Array($0.keys) } ?? []).sorted() {
                differences(
                    a[key], b[key], marks: (first?[key], second?[key]), unknown: unknowns?[key], path: path.isEmpty ? key : path + "." + key, into: &found,
                    depth: depth + 1)
            }
            return
        }
        if !isWhole, depth < maxDepth, let a = before as? [Any], let b = after as? [Any], a.count == b.count {
            let (first, second) = (marks.0 as? [Any], marks.1 as? [Any])
            let unknowns = unknown as? [Any]
            for index in a.indices {
                func at(_ list: [Any]?) -> Any? { list.flatMap { index < $0.count ? $0[index] : nil } }
                differences(
                    a[index], b[index], marks: (at(first), at(second)), unknown: at(unknowns), path: "\(path)[\(index)]", into: &found, depth: depth + 1)
            }
            return
        }
        guard before != nil || after != nil, !path.isEmpty else { return }
        let same: Bool
        if let a = before as? NSObject, let b = after as? NSObject { same = a.isEqual(b) } else { same = (before == nil || before is NSNull) && (after == nil || after is NSNull) }
        if !same { found.append(path) }
    }

    private static func collectReferences(
        _ module: [String: Any], module prefix: String?, into references: inout [String: [String: [String]]], scrub: (String) -> String, depth: Int
    ) {
        guard depth < 8 else { return }
        for resource in (module["resources"] as? [[String: Any]] ?? []).prefix(maxItems) {
            guard let address = resource["address"] as? String, let expressions = resource["expressions"] as? [String: Any] else { continue }
            var attributes: [String: [String]] = [:]
            for (attribute, expression) in expressions {
                guard let refs = (expression as? [String: Any])?["references"] as? [String], !refs.isEmpty else { continue }
                attributes[scrub(attribute)] = refs.prefix(20).map(scrub)
            }
            let full = prefix.map { $0 + "." + address } ?? address
            if !attributes.isEmpty { references[scrub(full)] = attributes }
        }
        for (name, call) in module["module_calls"] as? [String: Any] ?? [:] {
            guard let call = call as? [String: Any], let child = call["module"] as? [String: Any] else { continue }
            collectReferences(child, module: (prefix.map { $0 + "." } ?? "") + "module." + name, into: &references, scrub: scrub, depth: depth + 1)
        }
    }

    /// What runs over every kept string: credentials in text, URLs' passwords.
    package static func scrub(_ text: String) -> String { TerraformValidation.scrub(text) }

    package static let redaction = "••••••"
    /// A value shorter than this isn't hunted for inside other strings
    /// (`a`, `1`, `true` are everywhere); a leaf equal to it is still masked.
    package static let minimumSecret = 4
    /// Bounds the values collected: a plan of 20,000 `random_password`s still has every one.
    package static let maxSecrets = 50_000

    /// The strings a plan marks sensitive, wherever it marks them: a
    /// resource's or a drift's `before`/`after` under its mirrors, an
    /// output's value when either mirror marks it, a variable whose
    /// configuration says `sensitive`, an action's `config_values` under
    /// `config_sensitive`. Numbers by their text. Only what is hunted for;
    /// never kept.
    package static func sensitiveValues(in object: [String: Any]) -> Set<String> {
        var found: Set<String> = []
        func collect(_ raw: Any?, _ mirror: Any?, marked: Bool, depth: Int) {
            guard found.count < maxSecrets, depth < maxDepth, let raw, !(raw is NSNull) else { return }
            let here = marked || marksAll(mirror, of: raw)
            // Nothing marked here and no mirror to go down: nothing below is.
            guard here || mirror is [Any] || mirror is [String: Any] else { return }
            switch raw {
            case let string as String:
                if here, !string.isEmpty { found.insert(string) }
            case let number as NSNumber:
                if here, CFGetTypeID(number) != CFBooleanGetTypeID() { found.insert(number.stringValue) }
            case let list as [Any]:
                let marks = mirror as? [Any]
                for (index, item) in list.prefix(maxItems).enumerated() {
                    collect(item, marks.flatMap { index < $0.count ? $0[index] : nil }, marked: here, depth: depth + 1)
                }
            case let fields as [String: Any]:
                let marks = mirror as? [String: Any]
                if !here, let marks {
                    // Only where the mirror goes: the rest is unmarked.
                    for (key, mark) in marks.prefix(maxItems) { collect(fields[key], mark, marked: false, depth: depth + 1) }
                } else {
                    for (key, item) in fields.prefix(maxItems) { collect(item, marks?[key], marked: here, depth: depth + 1) }
                }
            default:
                break
            }
        }
        for key in ["resource_changes", "resource_drift"] {
            for change in (object[key] as? [[String: Any]] ?? []).prefix(maxResources) {
                let inner = change["change"] as? [String: Any] ?? [:]
                collect(inner["before"], inner["before_sensitive"], marked: false, depth: 0)
                collect(inner["after"], inner["after_sensitive"], marked: false, depth: 0)
            }
        }
        for (_, change) in object["output_changes"] as? [String: Any] ?? [:] {
            guard let change = change as? [String: Any] else { continue }
            let sensitive = isMarked(change["before_sensitive"]) || isMarked(change["after_sensitive"])
            collect(change["before"], change["before_sensitive"], marked: sensitive, depth: 0)
            collect(change["after"], change["after_sensitive"], marked: sensitive, depth: 0)
        }
        let configured = ((object["configuration"] as? [String: Any])?["root_module"] as? [String: Any])?["variables"] as? [String: Any] ?? [:]
        for (name, value) in object["variables"] as? [String: Any] ?? [:] {
            guard (configured[name] as? [String: Any])?["sensitive"] as? Bool == true else { continue }
            collect((value as? [String: Any])?["value"], nil, marked: true, depth: 0)
        }
        for invocation in (object["action_invocations"] as? [[String: Any]] ?? []).prefix(maxItems) {
            collect(invocation["config_values"], invocation["config_sensitive"], marked: false, depth: 0)
        }
        // What the state before it marks: a data source read already is in
        // no change, and what it read may be copied into one.
        if let prior = object["prior_state"] as? [String: Any], found.count < maxSecrets { found.formUnion(TerraformState.sensitiveValues(in: prior)) }
        return found
    }

    // MARK: Counts

    package struct Counts: Equatable, Sendable {
        package var create = 0, update = 0, delete = 0, replace = 0, forget = 0, moved = 0, imported = 0, drift = 0, actions = 0, reads = 0
        /// Changes whose action Overterm doesn't know.
        package var unknown = 0

        /// `+5 ~1 -3 ±2 →4 ⇣1 ⚠1 ⚡1`: the summary bar (2.2).
        package var bar: String {
            var parts = ["+\(create)", "~\(update)", "-\(delete)", "±\(replace)"]
            if forget > 0 { parts.append("⊘\(forget)") }
            if unknown > 0 { parts.append("?\(unknown)") }
            if moved > 0 { parts.append("→\(moved)") }
            if imported > 0 { parts.append("⇣\(imported)") }
            if drift > 0 { parts.append("⚠\(drift)") }
            if actions > 0 { parts.append("⚡\(actions)") }
            return parts.joined(separator: " ")
        }

        /// The CLI's own sentence, so the numbers match: a replace is one
        /// add and one destroy there.
        package var sentence: String {
            var parts: [String] = []
            if imported > 0 { parts.append("\(imported) to import") }
            parts += ["\(create + replace) to add", "\(update) to change", "\(delete + replace) to destroy"]
            var sentence = "Plan: " + parts.joined(separator: ", ") + "."
            if forget > 0 { sentence += " \(forget) to forget." }
            if unknown > 0 { sentence += " \(unknown) with an action Overterm doesn't know." }
            if actions > 0 { sentence += " Actions: \(actions) to invoke." }
            return sentence
        }
    }

    package var counts: Counts {
        var counts = Counts()
        for change in resourceChanges {
            if change.isMove { counts.moved += 1 }
            if change.isImport { counts.imported += 1 }
            switch change.action {
            case .create: counts.create += 1
            case .update: counts.update += 1
            case .delete: counts.delete += 1
            case .replace where change.forgetsOld:
                counts.create += 1
                counts.forget += 1
            case .replace: counts.replace += 1
            case .forget: counts.forget += 1
            case .read: counts.reads += 1
            case .unknown: counts.unknown += 1
            case .noop: break
            }
        }
        counts.drift = drift.count
        counts.actions = actions.count
        return counts
    }
}

/// The plan as text for an agent (`tf_plan_summary`, analysis 3.5):
/// counts, then every replace, delete and forget with its reason and what
/// forces it, actions, updates folded ×N with the attribute paths that
/// change, moves, imports, drift, outputs and variables by name. Only the
/// masked model is read; strings cut at 200 characters. Pure.
package enum TerraformPlanText {
    package static let cutLength = 200

    package static func cut(_ text: String, to length: Int = cutLength) -> String {
        text.count <= length ? text : String(text.prefix(length)) + "…"
    }

    /// Non-printables escaped (a `for_each` key may hold bidi or
    /// zero-width characters, 5.4): a control character, a direction mark
    /// or override, a zero-width one as its code point.
    package static func escaped(_ text: String) -> String {
        var out = ""
        for scalar in text.unicodeScalars {
            let value = scalar.value
            let hidden =
                value < 0x20 || (0x7F...0x9F).contains(value) || (0x200B...0x200F).contains(value) || (0x202A...0x202E).contains(value)
                || (0x2066...0x2069).contains(value) || value == 0xFEFF || value == 0x061C
            out += hidden ? String(format: "\\u{%04X}", value) : String(scalar)
        }
        return out
    }

    /// One output as the plan's slot says it (TF-G10).
    package struct OutputLine: Equatable, Sendable {
        package var name: String
        /// `"a" → "b"` for a change, the value for one that stays; a
        /// sensitive one only said to be.
        package var text: String
        package var changes: Bool
    }

    /// The plan's outputs, changed first — each `before → after`, both
    /// decoded through the same mirrors and masks — then the unchanged
    /// ones, which the slot folds. Names escaped, strings cut at `cut`.
    package static func outputLines(_ outputs: [TerraformPlan.OutputChange], cut: Int = 120) -> (changed: [OutputLine], unchanged: [OutputLine]) {
        var changed: [OutputLine] = []
        var unchanged: [OutputLine] = []
        for output in outputs {
            let name = escaped(output.name)
            guard output.changes else {
                let text = output.sensitive ? "sensitive" : (output.after ?? output.before).map { $0.said(cut: cut) } ?? "(none)"
                unchanged.append(OutputLine(name: name, text: text, changes: false))
                continue
            }
            let text: String
            if output.sensitive {
                text = "sensitive · " + output.actions.joined(separator: ", ")
            } else {
                let before = output.actions.contains("create") && !output.actions.contains("delete") ? "(none)" : output.before.map { $0.said(cut: cut) } ?? "(none)"
                let after = output.actions == ["delete"] ? "(removed)" : output.after.map { $0.said(cut: cut) } ?? "(none)"
                text = before + " → " + after
            }
            changed.append(OutputLine(name: name, text: text, changes: true))
        }
        return (changed, unchanged)
    }

    /// `causes`: each risky row's cause chain, said, by address (3.1, 3.5).
    package static func summary(_ plan: TerraformPlan, root: String, file: String?, causes: [String: String] = [:], limit: Int = 400) -> String {
        let counts = plan.counts
        var lines: [String] = []
        var head = "Plan of \(escaped(root))"
        if let file { head += " (\(escaped(file)))" }
        if let version = plan.terraformVersion { head += ", made by Terraform \(version)" }
        if let timestamp = plan.timestamp { head += " at \(timestamp)" }
        lines.append(head + ".")
        lines.append("\(counts.bar)   \(counts.sentence)")
        if plan.errored { lines.append("The plan errored: it can't be applied.") }
        if !plan.complete { lines.append("Partial: not every change is in it (-target, or deferred changes).") }
        if !plan.hasPriorState { lines.append("No prior state: everything in it is created anew.") }
        if plan.partlyUnderstood { lines.append("Partly understood: Overterm doesn't read \(plan.unknownKeys.joined(separator: ", ")) — left out.") }
        var budget = limit
        func add(_ line: String) {
            guard budget > 0 else { return }
            budget -= 1
            lines.append(budget == 0 ? "… (more left out)" : line)
        }
        let risky = plan.resourceChanges.filter(\.isRisky)
        if !risky.isEmpty || !plan.actions.isEmpty {
            lines.append("")
            lines.append("Destroys, replaces and forgets first:")
            for change in risky.sorted(by: { rank($0) < rank($1) }) {
                add(riskyLine(change, plan: plan))
                if let cause = causes[change.address], !cause.isEmpty { add("    why: " + cut(escaped(cause), to: 600)) }
            }
            for action in plan.actions {
                var line = "⚡ \(escaped(action.address)) (\(escaped(action.type)))"
                if let trigger = action.trigger { line += " — \(escaped(trigger))" }
                if let config = action.config { line += "; config \(config.said(cut: cutLength))" }
                add(line)
            }
        }
        let updates = fold(plan.resourceChanges.filter { $0.action == .update || $0.action == .create })
        if !updates.isEmpty {
            lines.append("")
            lines.append("Creates and updates:")
            for group in updates {
                let first = group[0]
                let symbol = first.action == .create ? "+" : "~"
                var line = "\(symbol) \(escaped(first.address))"
                if group.count > 1 { line += " ×\(group.count) (\(escaped(group.map(\.address).joined(separator: ", "))))" }
                if first.action == .update, !first.changedPaths.isEmpty { line += " — " + escaped(first.changedPaths.prefix(12).joined(separator: ", ")) }
                add(cut(line, to: 600))
            }
        }
        let moves = plan.resourceChanges.filter(\.isMove)
        if !moves.isEmpty {
            lines.append("")
            lines.append("Moved:")
            for change in moves { add("→ \(escaped(change.address)) ← \(escaped(change.previousAddress ?? "?"))") }
        }
        let imports = plan.resourceChanges.filter(\.isImport)
        if !imports.isEmpty {
            lines.append("")
            lines.append("Imported:")
            for change in imports { add("⇣ \(escaped(change.address)) ← \(escaped(cut(change.importingID ?? "?")))") }
        }
        if !plan.drift.isEmpty {
            lines.append("")
            lines.append("Changed outside Terraform (drift):")
            for change in plan.drift {
                add("⚠ \(escaped(change.address)) \(change.action.rawValue)" + (change.changedPaths.isEmpty ? "" : " — " + escaped(change.changedPaths.prefix(12).joined(separator: ", "))))
            }
        }
        let reads = plan.resourceChanges.filter { $0.action == .read }
        if !reads.isEmpty { lines.append("Data sources read during apply: \(reads.count).") }
        if !plan.outputs.isEmpty {
            lines.append("")
            lines.append(
                "Outputs: "
                    + plan.outputs.map { output in
                        let action = output.actions.joined(separator: ",")
                        if output.sensitive { return "\(escaped(output.name)) \(action) (sensitive)" }
                        return "\(escaped(output.name)) \(action)" + (output.after.map { " = " + $0.said(cut: cutLength) } ?? "")
                    }.joined(separator: "; "))
        }
        if !plan.variables.isEmpty {
            lines.append(
                "Variables (names only): "
                    + plan.variables.map { $0.name + ($0.sensitive ? " (sensitive)" : "") + ($0.ephemeral ? " (ephemeral)" : "") }.joined(separator: ", "))
        }
        if !plan.checks.isEmpty {
            let failing = plan.checks.filter { $0.status != "pass" }
            lines.append(failing.isEmpty ? "Checks: \(plan.checks.count) pass." : "Checks not passing: " + failing.map { "\($0.address) \($0.status)" }.joined(separator: ", "))
        }
        lines.append("")
        lines.append("Masked by Terraform's sensitive marks and Overterm's rules: a value marked sensitive is never shown.")
        return lines.joined(separator: "\n")
    }

    private static func rank(_ change: TerraformPlan.ResourceChange) -> Int {
        switch change.action {
        case .unknown: 0
        case .replace: 1
        case .delete: 2
        default: 3
        }
    }

    package static func riskyLine(_ change: TerraformPlan.ResourceChange, plan: TerraformPlan) -> String {
        let symbol: String
        let what: String
        switch change.action {
        case .replace:
            symbol = "±"
            what = TerraformPlanRows.replaceWords(change)
        case .forget:
            symbol = "⊘"
            what = "forget: kept in the cloud, out of state"
        case .unknown:
            symbol = "?"
            what = "an action Overterm doesn't know (\(escaped(cut(change.actions.joined(separator: ", "), to: 60))))"
        default:
            symbol = "-"
            what = change.deposed == nil ? "delete" : "delete its deposed object"
        }
        var line = "\(symbol) \(escaped(change.address))  \(what)"
        if let reason = change.reason { line += " — \(reason)" }
        if !change.replacePaths.isEmpty {
            let forcing = change.replacePaths.prefix(4).map { path -> String in
                let attribute = path.first ?? "?"
                let refs = plan.references[configAddress(change)]?[attribute] ?? []
                return ([path.joined(separator: ".")] + refs.prefix(3)).joined(separator: " ← ")
            }
            line += "; forced by " + escaped(forcing.joined(separator: "; "))
        }
        return cut(line, to: 600)
    }

    /// A resource's address in `configuration`: without its instance key,
    /// nor those of the modules it is in.
    package static func configAddress(_ change: TerraformPlan.ResourceChange) -> String { configAddress(change.address) }

    package static func configAddress(_ address: String) -> String {
        var out = String.UnicodeScalarView()
        var at = address.unicodeScalars.startIndex
        for key in keys(of: address) {
            out.append(contentsOf: address.unicodeScalars[at..<key.lowerBound])
            at = key.upperBound
        }
        out.append(contentsOf: address.unicodeScalars[at...])
        return String(out)
    }

    /// `address` without the instance key it ends with.
    package static func withoutLastKey(_ address: String) -> String {
        guard let last = keys(of: address).last, last.upperBound == address.unicodeScalars.endIndex else { return address }
        return String(address.unicodeScalars[..<last.lowerBound])
    }

    /// Where the instance keys of `address` are, brackets and all: `[0]`,
    /// `["a]b"]` — a quoted one may hold a bracket, and a quote behind a
    /// backslash.
    private static func keys(of address: String) -> [Range<String.Index>] {
        let scalars = address.unicodeScalars
        var found: [Range<String.Index>] = []
        var opened: String.Index?
        var isQuoted = false
        var at = scalars.startIndex
        while at < scalars.endIndex {
            let scalar = scalars[at]
            let next = scalars.index(after: at)
            if isQuoted, scalar == "\\", next < scalars.endIndex {
                at = scalars.index(after: next)
                continue
            }
            if opened == nil {
                if scalar == "[" { opened = at }
            } else if scalar == "\"" {
                isQuoted.toggle()
            } else if scalar == "]", !isQuoted, let start = opened {
                found.append(start..<next)
                opened = nil
            }
            at = next
        }
        return found
    }

    /// Rows with the same change folded, in first-seen order.
    package static func fold(_ changes: [TerraformPlan.ResourceChange]) -> [[TerraformPlan.ResourceChange]] {
        var order: [String] = []
        var groups: [String: [TerraformPlan.ResourceChange]] = [:]
        for change in changes {
            let key = change.foldKey
            if groups[key] == nil { order.append(key) }
            groups[key, default: []].append(change)
        }
        return order.map { groups[$0]! }
    }
}
