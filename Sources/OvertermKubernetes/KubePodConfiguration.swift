import Foundation

/// What a pod's spec, or a workload's template, sets: each container's
/// resources, probes, command and security, its environment and its
/// mounts, then the volumes and where the pod may be scheduled — what the
/// detail's Overview says of it without the YAML. A Secret, a ConfigMap, a
/// claim named there is a link; none is read. A value whose name looks
/// secret is masked, as in an agent's brief (the YAML tab has it). The
/// long parts are folded until pressed. Pure.
package enum KubePodConfiguration {
    package typealias Item = KubeOverview.Item
    package typealias Section = KubeOverview.Section

    /// `spec` a pod's; `namespace` where its Secrets, ConfigMaps and claims are.
    package static func sections(_ spec: [String: Any], namespace: String?) -> [Section] {
        var sections: [Section] = []
        let volumes = list(spec["volumes"])
        for (key, role) in [("initContainers", " (init)"), ("containers", "")] {
            for container in list(spec[key]) {
                let name = string(container["name"]) + role
                sections.append(Section(title: "\(name) · configuration", items: settings(container)))
                sections.append(Section(title: "\(name) · environment", items: environment(container, namespace: namespace), folds: true))
                sections.append(Section(title: "\(name) · mounts", items: mounts(container, volumes: volumes, namespace: namespace), folds: true))
            }
        }
        sections.append(Section(title: "Volumes", items: volumes.map { volume($0, namespace: namespace) }, folds: true))
        sections.append(Section(title: "Scheduling", items: scheduling(spec)))
        return sections.filter { !$0.items.isEmpty }
    }

    // MARK: A container

    package static func settings(_ container: [String: Any]) -> [Item] {
        var items: [Item] = []
        let resources = map(container["resources"])
        for (key, label) in [("requests", "Requests"), ("limits", "Limits")] {
            let values = map(resources[key])
            let said = values.keys.sorted().map { "\($0) \(string(values[$0]))" }.joined(separator: ", ")
            items.append(Item(label: label, value: said.isEmpty ? "none" : said, tone: said.isEmpty ? .dim : .plain))
        }
        for (key, label) in [("livenessProbe", "Liveness"), ("readinessProbe", "Readiness"), ("startupProbe", "Startup")] {
            if let probe = container[key] as? [String: Any] { items.append(Item(label: label, value: KubeAgentText.probe(probe))) }
        }
        for (key, label) in [("command", "Command"), ("args", "Arguments")] {
            if let words = container[key] as? [String], !words.isEmpty {
                items.append(Item(label: label, value: Secrets.maskArguments(words).joined(separator: " "), mono: true))
            }
        }
        if let folder = container["workingDir"] as? String { items.append(Item(label: "Working folder", value: folder, mono: true)) }
        if let policy = container["imagePullPolicy"] as? String { items.append(Item(label: "Image pull", value: policy)) }
        if let policy = container["restartPolicy"] as? String { items.append(Item(label: "Restart policy", value: policy)) }
        let security = map(container["securityContext"])
        if let user = security["runAsUser"] { items.append(Item(label: "Runs as user", value: string(user))) }
        let loose = [("privileged", "privileged"), ("allowPrivilegeEscalation", "may gain privileges")].filter { security[$0.0] as? Bool == true }.map(\.1)
        if !loose.isEmpty { items.append(Item(label: "Security", value: loose.joined(separator: ", "), tone: .waiting)) }
        let added = map(security["capabilities"])["add"] as? [String] ?? []
        if !added.isEmpty { items.append(Item(label: "Capabilities", value: added.joined(separator: ", "))) }
        return items
    }

    package static func environment(_ container: [String: Any], namespace: String?) -> [Item] {
        var items: [Item] = []
        for source in list(container["envFrom"]) {
            let prefix = (source["prefix"] as? String).map { "prefix \($0)" }
            if let secret = source["secretRef"] as? [String: Any] {
                items.append(Item(label: "every key of", value: "Secret \(string(secret["name"]))", link: link("Secret", secret["name"], namespace), detail: prefix))
            } else if let from = source["configMapRef"] as? [String: Any] {
                items.append(Item(label: "every key of", value: "ConfigMap \(string(from["name"]))", link: link("ConfigMap", from["name"], namespace), detail: prefix))
            }
        }
        for entry in list(container["env"]) {
            let name = string(entry["name"])
            let from = map(entry["valueFrom"])
            if let secret = from["secretKeyRef"] as? [String: Any] {
                items.append(
                    Item(label: name, value: "Secret \(string(secret["name"]))", link: link("Secret", secret["name"], namespace), detail: "key \(string(secret["key"]))"))
            } else if let config = from["configMapKeyRef"] as? [String: Any] {
                items.append(
                    Item(
                        label: name, value: "ConfigMap \(string(config["name"]))", link: link("ConfigMap", config["name"], namespace),
                        detail: "key \(string(config["key"]))"))
            } else if let field = from["fieldRef"] as? [String: Any] {
                items.append(Item(label: name, value: "field \(string(field["fieldPath"]))", tone: .dim))
            } else if let resource = from["resourceFieldRef"] as? [String: Any] {
                items.append(Item(label: name, value: string(resource["resource"]), tone: .dim))
            } else if !from.isEmpty {
                items.append(Item(label: name, value: "from elsewhere", tone: .dim))
            } else {
                let value = entry["value"] as? String ?? ""
                items.append(Item(label: name, value: value.isEmpty ? "empty" : Secrets.masked(name, value), tone: value.isEmpty ? .dim : .plain, mono: !value.isEmpty))
            }
        }
        return items
    }

    package static func mounts(_ container: [String: Any], volumes: [[String: Any]], namespace: String?) -> [Item] {
        list(container["volumeMounts"]).map { mount in
            let name = string(mount["name"])
            var item = volumes.first { string($0["name"]) == name }.map { volume($0, namespace: namespace) } ?? Item(label: name, value: name)
            item.label = string(mount["mountPath"])
            let said = [
                name, (mount["readOnly"] as? Bool) == true ? "read-only" : nil,
                (mount["subPath"] ?? mount["subPathExpr"]).map { "only \(string($0))" },
            ]
            item.detail = said.compactMap { $0 }.joined(separator: " · ")
            return item
        }
    }

    // MARK: The pod

    /// A volume by what it holds; a kind not told apart by its own name (`nfs`, `csi`).
    package static func volume(_ volume: [String: Any], namespace: String?) -> Item {
        let name = string(volume["name"])
        if let secret = volume["secret"] as? [String: Any] {
            return Item(label: name, value: "Secret \(string(secret["secretName"]))", link: link("Secret", secret["secretName"], namespace))
        }
        if let config = volume["configMap"] as? [String: Any] {
            return Item(label: name, value: "ConfigMap \(string(config["name"]))", link: link("ConfigMap", config["name"], namespace))
        }
        if let claim = volume["persistentVolumeClaim"] as? [String: Any] {
            return Item(label: name, value: "Claim \(string(claim["claimName"]))", link: link("PersistentVolumeClaim", claim["claimName"], namespace))
        }
        if let empty = volume["emptyDir"] as? [String: Any] {
            let said = [empty["medium"].map { string($0) }, empty["sizeLimit"].map { "up to \(string($0))" }].compactMap { $0 }.filter { !$0.isEmpty }
            return Item(label: name, value: (["Empty folder"] + said).joined(separator: " · "))
        }
        if let host = volume["hostPath"] as? [String: Any] {
            return Item(label: name, value: "Node's \(string(host["path"]))", tone: .waiting, mono: true)
        }
        if let projected = volume["projected"] as? [String: Any] {
            let sources = list(projected["sources"]).flatMap { source in
                source.keys.sorted().map { key -> String in
                    switch key {
                    case "secret": "Secret \(string(map(source[key])["name"]))"
                    case "configMap": "ConfigMap \(string(map(source[key])["name"]))"
                    case "serviceAccountToken": "service account token"
                    case "downwardAPI": "the pod's fields"
                    default: key
                    }
                }
            }
            return Item(label: name, value: sources.joined(separator: ", "))
        }
        return Item(label: name, value: volume.keys.filter { $0 != "name" }.sorted().first ?? "empty")
    }

    package static func scheduling(_ spec: [String: Any]) -> [Item] {
        var items: [Item] = []
        let selector = map(spec["nodeSelector"])
        if !selector.isEmpty {
            items.append(Item(label: "Node selector", value: selector.keys.sorted().map { "\($0)=\(string(selector[$0]))" }.joined(separator: ", "), mono: true))
        }
        let affinity = map(spec["affinity"])
        for (key, label) in [("nodeAffinity", "Node affinity"), ("podAffinity", "Pod affinity"), ("podAntiAffinity", "Pod anti-affinity")] {
            let rules = map(affinity[key])
            let required = rules["requiredDuringSchedulingIgnoredDuringExecution"]
            let must = (required as? [Any])?.count ?? list(map(required)["nodeSelectorTerms"]).count
            let should = list(rules["preferredDuringSchedulingIgnoredDuringExecution"]).count
            let said = [must > 0 ? "\(must) required" : nil, should > 0 ? "\(should) preferred" : nil].compactMap { $0 }
            if !said.isEmpty { items.append(Item(label: label, value: said.joined(separator: ", "))) }
        }
        for toleration in list(spec["tolerations"]) {
            let key = toleration["key"] as? String
            var said = key ?? "every taint"
            if let value = toleration["value"] as? String, !value.isEmpty { said += "=\(value)" }
            if let effect = toleration["effect"] as? String { said += ":\(effect)" }
            // Every pod has the two the server adds, for a node gone.
            let added = key == "node.kubernetes.io/not-ready" || key == "node.kubernetes.io/unreachable"
            if added, toleration["tolerationSeconds"] != nil { continue }
            items.append(Item(label: "Tolerates", value: said, mono: true, detail: toleration["tolerationSeconds"].map { "for \(string($0)) s" }))
        }
        for spread in list(spec["topologySpreadConstraints"]) {
            items.append(
                Item(label: "Spread over", value: string(spread["topologyKey"]), mono: true, detail: "at most \(string(spread["maxSkew"])) apart · \(string(spread["whenUnsatisfiable"]))"))
        }
        let host = [("hostNetwork", "network"), ("hostPID", "processes"), ("hostIPC", "IPC")].filter { spec[$0.0] as? Bool == true }.map(\.1)
        if !host.isEmpty { items.append(Item(label: "Shares the node's", value: host.joined(separator: ", "), tone: .waiting)) }
        if let grace = spec["terminationGracePeriodSeconds"] { items.append(Item(label: "Time to stop", value: "\(string(grace)) s")) }
        return items
    }

    private static func link(_ kind: String, _ name: Any?, _ namespace: String?) -> KubeLink? {
        guard let name = name as? String, !name.isEmpty else { return nil }
        return KubeLink(apiVersion: "v1", kind: kind, namespace: namespace, name: name)
    }

    private static func string(_ value: Any?) -> String { KubeOverview.string(value) }
    private static func map(_ value: Any?) -> [String: Any] { value as? [String: Any] ?? [:] }
    private static func list(_ value: Any?) -> [[String: Any]] { value as? [[String: Any]] ?? [] }
}
