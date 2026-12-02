import Foundation

// MARK: My Access (K8S-G7)

/// One of the cluster's RBAC rules as a SelfSubjectRulesReview gives it:
/// these verbs on these resources of these groups — only the objects
/// named, when it names any.
package struct KubeAccessRule: Equatable, Sendable {
    package var verbs: [String]
    package var apiGroups: [String]
    package var resources: [String]
    package var resourceNames: [String] = []

    package init(verbs: [String], apiGroups: [String], resources: [String], resourceNames: [String] = []) {
        self.verbs = verbs
        self.apiGroups = apiGroups
        self.resources = resources
        self.resourceNames = resourceNames
    }

    /// Whether it speaks of `resource` in `group` (the kind itself, not a subresource).
    package func covers(group: String, resource: String) -> Bool {
        (apiGroups.contains("*") || apiGroups.contains(group)) && (resources.contains("*") || resources.contains(resource))
    }
}

/// What the user may do in a namespace, as the cluster's authorizer
/// summarises it: the resource rules, how many non-resource ones, and
/// whether the answer is whole — a webhook authorizer's rules are never
/// in it (`incomplete`). A hint, said as one: a write is still reviewed
/// verb by verb before it is sent (`KubeAccessReview`). Pure.
package struct KubeAccessRules: Equatable, Sendable {
    package var resourceRules: [KubeAccessRule] = []
    package var nonResourceRules = 0
    package var incomplete = false
    package var evaluationError: String?

    package init(resourceRules: [KubeAccessRule] = [], nonResourceRules: Int = 0, incomplete: Bool = false, evaluationError: String? = nil) {
        self.resourceRules = resourceRules
        self.nonResourceRules = nonResourceRules
        self.incomplete = incomplete
        self.evaluationError = evaluationError
    }

    /// A SelfSubjectRulesReview's answer, read; nil when it isn't one.
    package static func review(_ data: Data) -> KubeAccessRules? {
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any], let status = object["status"] as? [String: Any] else {
            return nil
        }
        let rules = (status["resourceRules"] as? [[String: Any]] ?? []).map { rule in
            KubeAccessRule(
                verbs: rule["verbs"] as? [String] ?? [], apiGroups: rule["apiGroups"] as? [String] ?? [], resources: rule["resources"] as? [String] ?? [],
                resourceNames: rule["resourceNames"] as? [String] ?? [])
        }
        let error = (status["evaluationError"] as? String).flatMap { $0.isEmpty ? nil : $0 }
        return KubeAccessRules(
            resourceRules: rules, nonResourceRules: (status["nonResourceRules"] as? [Any])?.count ?? 0, incomplete: status["incomplete"] as? Bool ?? false,
            evaluationError: error)
    }

    /// `kubectl auth can-i --list`'s table read — a read-only context's
    /// way, its socket taking no POST: `Resources`, `Non-Resource URLs`,
    /// `Resource Names`, `Verbs`, columns where the header puts them, a
    /// resource said `deployments.apps` (`*.*` any). Nil without the header.
    package static func kubectlList(_ text: String) -> KubeAccessRules? {
        let lines = text.split(separator: "\n", omittingEmptySubsequences: true).map { Array($0) }
        guard let header = lines.first.map({ String($0) }), header.hasPrefix("Resources"),
            let urls = header.range(of: "Non-Resource URLs"), let names = header.range(of: "Resource Names"), let verbs = header.range(of: "Verbs")
        else { return nil }
        let starts = [
            0, header.distance(from: header.startIndex, to: urls.lowerBound), header.distance(from: header.startIndex, to: names.lowerBound),
            header.distance(from: header.startIndex, to: verbs.lowerBound),
        ]
        func column(_ line: [Character], _ index: Int) -> String {
            let start = min(starts[index], line.count)
            let end = index + 1 < starts.count ? min(starts[index + 1], line.count) : line.count
            return String(line[start..<max(start, end)]).trimmingCharacters(in: .whitespaces)
        }
        func list(_ cell: String) -> [String] {
            cell.trimmingCharacters(in: CharacterSet(charactersIn: "[]")).split(separator: " ").map(String.init)
        }
        var rules = KubeAccessRules()
        for line in lines.dropFirst() {
            let resource = column(line, 0)
            if resource.isEmpty {
                if !list(column(line, 1)).isEmpty { rules.nonResourceRules += 1 }
                continue
            }
            var name = resource
            var group = ""
            if let dot = resource.firstIndex(of: ".") {
                name = String(resource[..<dot])
                group = String(resource[resource.index(after: dot)...])
                // `deployments.apps/scale`: the subresource goes with the resource.
                if let slash = group.firstIndex(of: "/") {
                    name += String(group[slash...])
                    group = String(group[..<slash])
                }
            }
            rules.resourceRules.append(
                KubeAccessRule(verbs: list(column(line, 3)), apiGroups: [group], resources: [name], resourceNames: list(column(line, 2))))
        }
        return rules
    }
}

/// `POST /apis/authorization.k8s.io/v1/selfsubjectrulesreviews` — a
/// review: it reads and changes nothing, but it is a POST, so only a
/// writable context's socket takes it (`KubeProxyFlags` refuses every
/// method but GET on a read-only one). Pure.
package enum KubeRulesReview {
    package static let path = "/apis/authorization.k8s.io/v1/selfsubjectrulesreviews"
    /// Who the user is (authentication.k8s.io, 1.28+): a review too.
    package static let whoAmIPath = "/apis/authentication.k8s.io/v1/selfsubjectreviews"

    package static func request(namespace: String) -> KubeWriteRequest {
        let review: [String: Any] = ["apiVersion": "authorization.k8s.io/v1", "kind": "SelfSubjectRulesReview", "spec": ["namespace": namespace]]
        return KubeWriteRequest(method: .POST, path: path, body: KubeWrites.encode(review), contentType: "application/json")
    }

    package static func whoAmIRequest() -> KubeWriteRequest {
        let review: [String: Any] = ["apiVersion": "authentication.k8s.io/v1", "kind": "SelfSubjectReview"]
        return KubeWriteRequest(method: .POST, path: whoAmIPath, body: KubeWrites.encode(review), contentType: "application/json")
    }

    /// A SelfSubjectReview's user: `alice (groups: dev, system:authenticated)`.
    package static func whoAmI(_ data: Data) -> String? {
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
            let info = ((object["status"] as? [String: Any])?["userInfo"]) as? [String: Any], let name = info["username"] as? String, !name.isEmpty
        else { return nil }
        let groups = info["groups"] as? [String] ?? []
        return groups.isEmpty ? name : "\(name) (groups: \(groups.joined(separator: ", ")))"
    }

    /// `kubectl auth can-i --list` for a read-only context.
    package static func kubectlArguments(context: String, namespace: String, cacheDirectory: String? = nil) -> [String] {
        var arguments = ["auth", "can-i", "--list", "--context", context, "-n", namespace]
        if let cacheDirectory { arguments += ["--cache-dir", cacheDirectory] }
        return arguments + ["--request-timeout=15s"]
    }
}

/// What a kind's cell says: the verbs allowed on any object, and those
/// allowed only on objects named by a rule. Pure.
package struct KubeAccessCell: Equatable, Sendable {
    package enum Level: Int, Comparable, Sendable {
        case none, named, read, write, all
        package static func < (lhs: Level, rhs: Level) -> Bool { lhs.rawValue < rhs.rawValue }
    }

    /// The verbs a cell speaks of, in the order it says them.
    package static let verbs = ["get", "list", "watch", "create", "update", "patch", "delete", "deletecollection"]
    private static let read: Set<String> = ["get", "list", "watch"]
    private static let write: Set<String> = ["create", "update", "patch"]

    package var verbs: Set<String> = []
    /// Allowed only on the objects a rule names.
    package var named: Set<String> = []

    package init(verbs: Set<String> = [], named: Set<String> = []) {
        self.verbs = verbs
        self.named = named.subtracting(verbs)
    }

    /// The rules' union for one kind.
    package init(group: String, resource: String, rules: [KubeAccessRule]) {
        var verbs: Set<String> = []
        var named: Set<String> = []
        for rule in rules where rule.covers(group: group, resource: resource) {
            let said = rule.verbs.contains("*") ? Set(Self.verbs) : Set(rule.verbs).intersection(Self.verbs)
            if rule.resourceNames.isEmpty { verbs.formUnion(said) } else { named.formUnion(said) }
        }
        self.init(verbs: verbs, named: named)
    }

    package var level: Level {
        if verbs.isSuperset(of: Self.verbs) { return .all }
        if !verbs.intersection(Self.write.union(["delete", "deletecollection"])).isEmpty { return .write }
        if !verbs.isEmpty { return .read }
        return named.isEmpty ? .none : .named
    }

    private static func words(_ verbs: Set<String>) -> [String] {
        var words: [String] = []
        if verbs.isSuperset(of: read) { words.append("read") } else { words += ["get", "list", "watch"].filter(verbs.contains) }
        if verbs.isSuperset(of: write) { words.append("write") } else { words += ["create", "update", "patch"].filter(verbs.contains) }
        if verbs.contains("delete") { words.append("delete") }
        return words
    }

    /// `all`, `read`, `read, write, delete`, `get, list`, `—`; what is
    /// allowed only by name after it: `read; get by name`.
    package var said: String {
        if level == .all, named.isEmpty { return "all" }
        var parts: [String] = []
        if level == .all { parts.append("all") } else if !verbs.isEmpty { parts.append(Self.words(verbs).joined(separator: ", ")) }
        if !named.isEmpty { parts.append(Self.words(named).joined(separator: ", ") + " by name") }
        return parts.isEmpty ? "—" : parts.joined(separator: "; ")
    }

    /// Every verb, for its tooltip: `get list watch` — and by name.
    package var exact: String {
        let all = Self.verbs.filter(verbs.contains)
        let some = Self.verbs.filter(named.contains)
        var text = all.isEmpty ? "No verb on every object" : all.joined(separator: " ")
        if !some.isEmpty { text += " — only on the objects a rule names: " + some.joined(separator: " ") }
        return text
    }
}

/// The grid My Access draws: a row a kind, a cell a namespace; the
/// cluster's own kinds a cell each, from the first namespace's rules (a
/// cluster-scoped kind is granted cluster-wide alone). Pure.
package enum KubeMyAccess {
    /// The most namespaces a window reviews: the page's own cap.
    package static let namespaceCap = KubeScope.watchCap
    /// The sections whose kinds are rows.
    package static let sections: [KubeSection] = [.workloads, .network, .config, .storage, .cluster]

    package struct Row: Equatable, Identifiable, Sendable {
        package var kind: KubeResourceKind
        /// One per column (a namespaced kind), or one (a cluster's kind).
        package var cells: [KubeAccessCell?]
        package var id: String { kind.fullName }
    }

    /// The kinds the page offers, in its sections' order: the namespaced
    /// ones, then the cluster's.
    package static func kinds(in catalog: KubeKindCatalog) -> (namespaced: [KubeResourceKind], cluster: [KubeResourceKind]) {
        let all = sections.flatMap { catalog.kinds(in: $0) }
        return (all.filter(\.namespaced), all.filter { !$0.namespaced })
    }

    /// The namespaces a window reviews: those the page shows, else the
    /// context's own (its kubeconfig's, else `default`); never more than
    /// the cap, the rest counted.
    package static func namespaces(scope: KubeScope, context: KubeContext) -> (names: [String], cut: Int, all: Bool) {
        guard let names = scope.names, !names.isEmpty else {
            let own = context.settings.defaultNamespace ?? context.namespace
            return ([own.flatMap { $0.isEmpty ? nil : $0 } ?? "default"], 0, true)
        }
        return (Array(names.prefix(namespaceCap)), max(0, names.count - namespaceCap), false)
    }

    /// A row for each kind; a column not answered yet is nil.
    package static func rows(_ kinds: [KubeResourceKind], columns: [KubeAccessRules?]) -> [Row] {
        kinds.map { kind in
            Row(kind: kind, cells: columns.map { $0.map { KubeAccessCell(group: kind.group, resource: kind.resource, rules: $0.resourceRules) } })
        }
    }

    /// What the window says under its grid, from the answers.
    package static func notes(_ answers: [(namespace: String, rules: KubeAccessRules)]) -> [String] {
        var notes: [String] = []
        let incomplete = answers.filter(\.rules.incomplete).map(\.namespace)
        if !incomplete.isEmpty {
            notes.append(
                "The cluster's answer for \(incomplete.joined(separator: ", ")) is incomplete: an authorizer it can't list (a webhook) may allow more.")
        }
        for (namespace, rules) in answers {
            if let error = rules.evaluationError { notes.append("\(namespace): \(error)") }
        }
        return notes
    }
}

// MARK: Who holds a role

/// A RoleBinding or ClusterRoleBinding: the role it names and who it
/// gives it to. Pure.
package struct KubeRoleBinding: Equatable, Sendable, Identifiable {
    package struct Subject: Equatable, Sendable {
        package var kind: String
        package var name: String
        package var namespace: String?

        /// `User alice`, `Group dev`, `ServiceAccount shop/web`.
        package var said: String { kind + " " + (namespace.map { "\($0)/" } ?? "") + name }
    }

    /// `RoleBinding` or `ClusterRoleBinding`.
    package var kind: String
    package var namespace: String?
    package var name: String
    /// `Role` or `ClusterRole`.
    package var roleKind: String
    package var roleName: String
    package var subjects: [Subject]

    package var id: String { "\(kind)/\(namespace ?? "")/\(name)" }

    /// The role it names: a Role in the binding's namespace, a ClusterRole
    /// by name alone.
    package var role: KubeRoleKey {
        KubeRoleKey(kind: roleKind, namespace: roleKind == "Role" ? namespace : nil, name: roleName)
    }

    /// A list's bindings (`RoleBindingList`, `ClusterRoleBindingList`):
    /// only their names, the role and the subjects are read.
    package static func list(_ data: Data, kind: String) -> (bindings: [KubeRoleBinding], more: Bool) {
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return ([], false) }
        let more = ((object["metadata"] as? [String: Any])?["continue"] as? String).map { !$0.isEmpty } ?? false
        let bindings = (object["items"] as? [[String: Any]] ?? []).compactMap { item -> KubeRoleBinding? in
            let metadata = item["metadata"] as? [String: Any] ?? [:]
            guard let name = metadata["name"] as? String, let ref = item["roleRef"] as? [String: Any], let roleKind = ref["kind"] as? String,
                let roleName = ref["name"] as? String
            else { return nil }
            let subjects = (item["subjects"] as? [[String: Any]] ?? []).compactMap { subject -> Subject? in
                guard let kind = subject["kind"] as? String, let name = subject["name"] as? String else { return nil }
                return Subject(kind: kind, name: name, namespace: (subject["namespace"] as? String).flatMap { $0.isEmpty ? nil : $0 })
            }
            return KubeRoleBinding(
                kind: kind, namespace: metadata["namespace"] as? String, name: name, roleKind: roleKind, roleName: roleName, subjects: subjects)
        }
        return (bindings, more)
    }
}

/// A role as bindings name it.
package struct KubeRoleKey: Hashable, Sendable, Comparable {
    package var kind: String
    package var namespace: String?
    package var name: String

    /// `ClusterRole admin`, `Role shop/reader`.
    package var said: String { kind + " " + (namespace.map { "\($0)/" } ?? "") + name }

    package static func < (lhs: KubeRoleKey, rhs: KubeRoleKey) -> Bool {
        (lhs.name, lhs.kind, lhs.namespace ?? "") < (rhs.name, rhs.kind, rhs.namespace ?? "")
    }
}

/// The reverse lookup: each role with the bindings that name it, from
/// the two lists read. Pure.
package enum KubeRoleHolders {
    /// Each list's one page, and its bytes.
    package static let bindingLimit = 500
    package static let bindingBytes = 16 << 20
    /// The most roles shown at once; the rest counted.
    package static let shownCap = 200

    package struct Holding: Equatable, Sendable, Identifiable {
        package var role: KubeRoleKey
        package var bindings: [KubeRoleBinding]
        package var id: KubeRoleKey { role }
    }

    /// Roles whose name, or a binding's name or subject, holds `filter`
    /// (any case); every role for an empty one.
    package static func holdings(_ bindings: [KubeRoleBinding], filter: String = "") -> (holdings: [Holding], cut: Int) {
        let needle = filter.trimmingCharacters(in: .whitespaces).lowercased()
        let grouped = Dictionary(grouping: bindings, by: \.role)
        var holdings = grouped.map { Holding(role: $0.key, bindings: $0.value.sorted { ($0.kind, $0.namespace ?? "", $0.name) < ($1.kind, $1.namespace ?? "", $1.name) }) }
            .sorted { $0.role < $1.role }
        if !needle.isEmpty {
            holdings = holdings.filter { holding in
                holding.role.name.lowercased().contains(needle)
                    || holding.bindings.contains { binding in
                        binding.name.lowercased().contains(needle) || binding.subjects.contains { $0.name.lowercased().contains(needle) }
                    }
            }
        }
        let cut = max(0, holdings.count - shownCap)
        return (Array(holdings.prefix(shownCap)), cut)
    }

    /// The two lists' paths: ClusterRoleBindings, and RoleBindings in each
    /// namespace shown (across the cluster when all are).
    package static func paths(namespaces: [String]?, limit: Int) -> [(path: String, kind: String, place: String)] {
        let base = "/apis/rbac.authorization.k8s.io/v1"
        let query = [("limit", String(limit))]
        var paths = [(KubePath.query(base + "/clusterrolebindings", query), "ClusterRoleBinding", "the cluster")]
        if let namespaces {
            for namespace in namespaces {
                paths.append((KubePath.query(base + "/namespaces/\(KubePath.segment(namespace))/rolebindings", query), "RoleBinding", namespace))
            }
        } else {
            paths.append((KubePath.query(base + "/rolebindings", query), "RoleBinding", "every namespace"))
        }
        return paths
    }
}
