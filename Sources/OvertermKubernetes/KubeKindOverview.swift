import Foundation
import OvertermCore

// MARK: The Overview of the kinds that set things up, and of any other

extension KubeOverview {
    /// The longest list of rows a spec or a status without its own words gets.
    package static let maxGenericRows = 40

    // MARK: Autoscaling

    /// What it scales, between which bounds, each metric now against its
    /// target, and how fast it may go.
    static func autoscaler(_ object: [String: Any], into overview: inout KubeOverview) {
        let spec = object["spec"] as? [String: Any] ?? [:]
        let namespace = (object["metadata"] as? [String: Any])?["namespace"] as? String
        if let target = spec["scaleTargetRef"] as? [String: Any], let kind = target["kind"] as? String, let name = target["name"] as? String {
            let link = KubeLink(apiVersion: target["apiVersion"] as? String ?? "apps/v1", kind: kind, namespace: namespace, name: name)
            overview.facts.append(Item(label: "Scales", value: "\(kind) \(name)", link: link))
        }
        guard let status = KubeMetricsReader.hpa(object) else { return }
        overview.facts.append(
            Item(
                label: "Replicas", value: status.current == status.desired ? "\(status.current)" : "\(status.current), going to \(status.desired)",
                tone: status.current == status.desired ? .good : .waiting, detail: "between \(status.min) and \(status.max)"))
        if status.scalingLimited { overview.facts.append(Item(label: "Held back", value: "by its bounds: it would scale further", tone: .waiting)) }
        let metrics = status.metrics.map { metric in
            Item(
                label: metric.name, value: "\(metric.current ?? "not read") of \(metric.target ?? "no target")", tone: metric.current == nil ? .waiting : .plain)
        }
        if !metrics.isEmpty { overview.sections.append(Section(title: "Metrics, now of target", items: metrics)) }
        var behavior: [Item] = []
        for (key, label) in [("scaleUp", "Up"), ("scaleDown", "Down")] {
            guard let rules = (spec["behavior"] as? [String: Any])?[key] as? [String: Any] else { continue }
            var said = (rules["policies"] as? [[String: Any]] ?? []).map { policy in
                "\(string(policy["value"]))\(policy["type"] as? String == "Percent" ? "%" : " pods") every \(string(policy["periodSeconds"])) s"
            }
            if rules["selectPolicy"] as? String == "Disabled" { said = ["never"] }
            if let window = rules["stabilizationWindowSeconds"] { said.append("steady for \(string(window)) s first") }
            if !said.isEmpty { behavior.append(Item(label: label, value: said.joined(separator: " · "))) }
        }
        if !behavior.isEmpty { overview.sections.append(Section(title: "How fast", items: behavior)) }
    }

    // MARK: Access

    /// A Role's or a ClusterRole's rules: what may be done to what.
    static func role(_ object: [String: Any], into overview: inout KubeOverview) {
        let rules = (object["rules"] as? [[String: Any]] ?? []).map { rule -> Item in
            func words(_ key: String) -> [String] { rule[key] as? [String] ?? [] }
            let verbs = words("verbs")
            let urls = words("nonResourceURLs")
            let groups = words("apiGroups").map { $0.isEmpty ? "core" : $0 == "*" ? "every group" : $0 }
            let everything = verbs.contains("*")
            var detail = urls.isEmpty ? "in \(groups.joined(separator: ", "))" : "URLs"
            if !words("resourceNames").isEmpty { detail += " · only \(words("resourceNames").joined(separator: ", "))" }
            return Item(
                label: everything ? "every verb" : verbs.joined(separator: ", "),
                value: (urls.isEmpty ? words("resources").map { $0 == "*" ? "every resource" : $0 } : urls).joined(separator: ", "),
                tone: everything && words("resources").contains("*") ? .waiting : .plain, detail: detail)
        }
        if rules.isEmpty { overview.facts.append(Item(label: "Rules", value: "none: it allows nothing", tone: .dim)) }
        if object["aggregationRule"] != nil { overview.facts.append(Item(label: "Made of", value: "other roles, picked by their labels")) }
        if !rules.isEmpty { overview.sections.append(Section(title: "Allows", items: rules)) }
    }

    /// A RoleBinding's or a ClusterRoleBinding's: which role, to whom.
    static func binding(_ object: [String: Any], into overview: inout KubeOverview) {
        let namespace = (object["metadata"] as? [String: Any])?["namespace"] as? String
        if let role = object["roleRef"] as? [String: Any], let kind = role["kind"] as? String, let name = role["name"] as? String {
            let link = KubeLink(
                apiVersion: "rbac.authorization.k8s.io/v1", kind: kind, namespace: kind == "ClusterRole" ? nil : namespace, name: name)
            overview.facts.append(Item(label: "Gives", value: "\(kind) \(name)", link: link))
            overview.facts.append(Item(label: "Where", value: namespace.map { "in \($0)" } ?? "in every namespace"))
        }
        let subjects = (object["subjects"] as? [[String: Any]] ?? []).map { subject -> Item in
            let (kind, name) = (subject["kind"] as? String ?? "", subject["name"] as? String ?? "")
            let home = subject["namespace"] as? String ?? namespace
            let account = kind == "ServiceAccount"
            return Item(
                label: kind, value: name, link: account ? KubeLink(apiVersion: "v1", kind: kind, namespace: home, name: name) : nil,
                detail: account ? home.map { "in \($0)" } : nil)
        }
        overview.sections.append(Section(title: "To", items: subjects.isEmpty ? [Item(label: "Nobody", value: "it names no subject", tone: .dim)] : subjects))
    }

    // MARK: Storage

    static func storageClass(_ object: [String: Any], into overview: inout KubeOverview) {
        let annotations = (object["metadata"] as? [String: Any])?["annotations"] as? [String: Any] ?? [:]
        if annotations["storageclass.kubernetes.io/is-default-class"] as? String == "true" {
            overview.facts.append(Item(label: "Default", value: "yes: a claim naming no class gets it", tone: .good))
        }
        for (key, label) in [("provisioner", "Provisioner"), ("reclaimPolicy", "Reclaim policy"), ("volumeBindingMode", "Binds")] {
            if let value = object[key] as? String { overview.facts.append(Item(label: label, value: value)) }
        }
        overview.facts.append(Item(label: "Grows", value: object["allowVolumeExpansion"] as? Bool == true ? "yes" : "no"))
        if let options = object["mountOptions"] as? [String], !options.isEmpty {
            overview.facts.append(Item(label: "Mount options", value: options.joined(separator: ", "), mono: true))
        }
        let parameters = object["parameters"] as? [String: Any] ?? [:]
        if !parameters.isEmpty { overview.sections.append(Section(title: "Parameters", items: rows(parameters))) }
    }

    // MARK: Admission

    /// A webhook configuration's: whom each one calls, for what, and what
    /// happens when it doesn't answer — a failing one that refuses stops writes.
    static func webhooks(_ object: [String: Any], into overview: inout KubeOverview) {
        for hook in object["webhooks"] as? [[String: Any]] ?? [] {
            var items: [Item] = []
            let client = hook["clientConfig"] as? [String: Any] ?? [:]
            if let service = client["service"] as? [String: Any], let name = service["name"] as? String {
                let namespace = service["namespace"] as? String
                items.append(
                    Item(
                        label: "Calls", value: "Service \(namespace.map { "\($0)/" } ?? "")\(name)",
                        link: KubeLink(apiVersion: "v1", kind: "Service", namespace: namespace, name: name), detail: service["path"] as? String))
            } else if let url = client["url"] as? String {
                items.append(Item(label: "Calls", value: shown(url, at: ["url"]), mono: true))
            }
            let refuses = hook["failurePolicy"] as? String != "Ignore"
            items.append(Item(label: "When it fails", value: refuses ? "the request is refused" : "the request goes on", tone: refuses ? .waiting : .plain))
            for rule in hook["rules"] as? [[String: Any]] ?? [] {
                func words(_ key: String) -> String { (rule[key] as? [String] ?? []).map { $0.isEmpty ? "core" : $0 }.joined(separator: ", ") }
                items.append(Item(label: words("operations"), value: words("resources"), detail: "in \(words("apiGroups"))"))
            }
            if let selector = KubeSelector.text(hook["namespaceSelector"]), !selector.isEmpty {
                items.append(Item(label: "Namespaces", value: selector, mono: true))
            }
            if let timeout = hook["timeoutSeconds"] { items.append(Item(label: "Waits", value: "\(string(timeout)) s")) }
            overview.sections.append(Section(title: hook["name"] as? String ?? "Webhook", items: items))
        }
    }

    // MARK: Any other kind

    /// A kind without its own words — a custom resource, mostly: its spec
    /// and its status as rows, its pod template as a workload's.
    static func anyKind(_ object: [String: Any], into overview: inout KubeOverview) {
        let namespace = (object["metadata"] as? [String: Any])?["namespace"] as? String
        var spec = object["spec"] as? [String: Any] ?? [:]
        var pod: [Section] = []
        if let template = (spec["template"] as? [String: Any])?["spec"] as? [String: Any], template["containers"] is [Any] {
            pod = KubePodConfiguration.sections(template, namespace: namespace)
            spec["template"] = nil
        }
        // The conditions have their own section.
        var status = object["status"] as? [String: Any] ?? [:]
        status["conditions"] = nil
        status["observedGeneration"] = nil
        for (title, values) in [("Status", status), ("Spec", spec)] where !values.isEmpty {
            overview.sections.append(Section(title: title, items: rows(values)))
        }
        overview.sections += pod
    }

    /// `values` as rows, three levels down: a value by its path
    /// (`strategy.type`), a short list joined, anything deeper as a count —
    /// the YAML tab has it. What looks like a credential, by its name or by
    /// its own shape, is masked.
    package static func rows(_ values: [String: Any]) -> [Item] {
        var items: [Item] = []
        func add(_ value: Any, _ path: [String]) {
            let label = path.joined(separator: ".")
            if let map = value as? [String: Any] {
                if map.isEmpty { return items.append(Item(label: label, value: "empty", tone: .dim)) }
                guard path.count < 3 else { return items.append(Item(label: label, value: "\(map.count) field\(map.count == 1 ? "" : "s"), in the YAML tab", tone: .dim)) }
                for key in map.keys.sorted() { add(map[key]!, path + [key]) }
            } else if let list = value as? [Any] {
                let plain = list.filter { !($0 is [String: Any]) && !($0 is [Any]) }
                if list.isEmpty {
                    items.append(Item(label: label, value: "none", tone: .dim))
                } else if plain.count == list.count, list.count <= 10 {
                    items.append(Item(label: label, value: clipped(list.map { shown($0, at: path) }.joined(separator: ", "), 400)))
                } else {
                    items.append(Item(label: label, value: "\(list.count) item\(list.count == 1 ? "" : "s"), in the YAML tab", tone: .dim))
                }
            } else {
                let said = clipped(shown(value, at: path), 400)
                items.append(Item(label: label, value: said.isEmpty ? "empty" : said, tone: said.isEmpty ? .dim : .plain))
            }
        }
        for key in values.keys.sorted() { add(values[key]!, [key]) }
        guard items.count > maxGenericRows else { return items }
        return Array(items.prefix(maxGenericRows)) + [Item(label: "", value: "and \(items.count - maxGenericRows) more, in the YAML tab", tone: .dim)]
    }

    /// A value at `path`, masked when a word of the path names a secret —
    /// but the name of one (`secretName`, `secretRef.name`) — or when it is
    /// a token itself, or a URL with a password.
    private static func shown(_ value: Any, at path: [String]) -> String {
        let said = string(value)
        guard value is String, let last = path.last else { return said }
        let parent = path.dropLast().last ?? ""
        let reference = ["Ref", "Selector", "Reference"].contains { parent.hasSuffix($0) } && ["name", "namespace", "key", "kind"].contains(last)
        let names = reference || last == "name" || last.hasSuffix("Name") || last.hasSuffix("Namespace")
        if !names, path.contains(where: { Secrets.isSecret($0) || Secrets.isSecretColumn($0) }) { return Secrets.mask(said) }
        return Secrets.maskTokens(in: Secrets.maskURLs(in: said)).text
    }
}
