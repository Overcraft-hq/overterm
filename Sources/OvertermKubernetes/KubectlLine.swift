import Foundation

/// Copy as kubectl (`k`, the right-click menu, the detail's button): the
/// kubectl command that shows what the page shows — a list with its
/// namespace and the selectors sent to the server, one object's YAML, an
/// object's events — always with `--context`, so it runs against the
/// context on the page whatever kubectl's current one is
/// (docs/design/kubernetes/analysis.md, 3.14). It is only text for the
/// user to run: copying is offered on every class, production too.
///
/// Every word that isn't ours is quoted for zsh (and any POSIX shell):
/// bare when it is only letters, digits and `_ . / : @ + , -` with no `=`
/// or `-` in front, else in single quotes — where zsh expands nothing, not
/// `!`, `*`, `$` or `~` — a quote inside as `'\''`. A command never holds
/// a Secret's value: it names objects and selectors, nothing read from one,
/// and a Secret's own command is `describe`, which prints its keys' sizes
/// as the masked detail does, not `-o yaml`, which would print them. Pure.
package enum KubectlLine {
    /// The list: `kubectl --context C get deploy -n NS -l app=web --field-selector status.phase=Running`.
    /// Several namespaces are a command each, a line each: kubectl's `-n`
    /// takes one.
    package static func list(
        context: String, kind: KubeResourceKind, scope: KubeScope, selectors: KubeListSelectors = KubeListSelectors(), wide: Bool = false,
        discovery: KubeDiscovery? = nil
    ) -> String {
        if kind.namespaced, case .namespaces = scope {
            return (scope.names ?? []).map { list(context: context, kind: kind, scope: .namespace($0), selectors: selectors, wide: wide, discovery: discovery) }
                .joined(separator: "\n")
        }
        var words = ["kubectl", "--context", quoted(context), "get", quoted(resource(kind, in: discovery))]
        if kind.namespaced {
            if let name = scope.namespace(for: kind) { words += ["-n", quoted(name)] } else { words.append("-A") }
        }
        if let label = selectors.label { words += ["-l", quoted(label)] }
        if let field = selectors.field { words += ["--field-selector", quoted(field)] }
        if wide { words += ["-o", "wide"] }
        return words.joined(separator: " ")
    }

    /// One object as the detail's YAML shows it:
    /// `kubectl --context C -n NS get deploy NAME -o yaml` — a Secret
    /// `describe`d instead, its values left out.
    package static func object(_ ref: KubeObjectRef, discovery: KubeDiscovery? = nil) -> String {
        var words = ["kubectl", "--context", quoted(ref.context)]
        if let namespace = ref.namespace { words += ["-n", quoted(namespace)] }
        if ref.isSecret {
            words += ["describe", quoted(resource(ref.kind, in: discovery)), quoted(ref.name)]
        } else {
            words += ["get", quoted(resource(ref.kind, in: discovery)), quoted(ref.name), "-o", "yaml"]
        }
        return words.joined(separator: " ")
    }

    /// An object's events, as its Events tab lists them:
    /// `kubectl --context C -n NS events --for deploy/NAME`. A cluster-wide
    /// object's (a node's) are in whichever namespace reported them: `-A`,
    /// after `events` — it is that command's flag, not a global one like
    /// `--context` and `-n`, and kubectl refuses it before the subcommand.
    package static func events(for ref: KubeObjectRef, discovery: KubeDiscovery? = nil) -> String {
        var words = ["kubectl", "--context", quoted(ref.context)]
        if let namespace = ref.namespace { words += ["-n", quoted(namespace)] }
        words.append("events")
        if ref.namespace == nil { words.append("-A") }
        words += ["--for", quoted(resource(ref.kind, in: discovery) + "/" + ref.name)]
        return words.joined(separator: " ")
    }

    /// A pod's log, as its Logs tab shows it:
    /// `kubectl --context C -n NS logs POD -c CONTAINER --previous --since=1h --timestamps`.
    /// From a time on (`sinceTime`, "Logs from here"): `--since-time=` in place of `--since`.
    package static func logs(
        context: String, namespace: String, pod: String, container: String?, previous: Bool, since: KubeLogSince, timestamps: Bool, sinceTime: Date? = nil
    ) -> String {
        var words = ["kubectl", "--context", quoted(context), "-n", quoted(namespace), "logs", quoted(pod)]
        if let container { words += ["-c", quoted(container)] }
        if previous { words.append("--previous") }
        if let sinceTime {
            words.append("--since-time=\(KubeLogQuery.sinceTime(sinceTime))")
        } else if since != .all {
            words.append("--since=\(since.rawValue)")
        }
        if timestamps { words.append("--timestamps") }
        return words.joined(separator: " ")
    }

    /// The Metrics tab of a node, a namespace or a workload, as `kubectl top`
    /// says it: the node; the namespace's pods; the workload's pods by its selector.
    package static func top(_ ref: KubeObjectRef, selector: String?) -> String? {
        let context = ["kubectl", "--context", quoted(ref.context)]
        switch ref.metricsSubject {
        case .node: return (context + ["top", "node", quoted(ref.name)]).joined(separator: " ")
        case .namespace: return (context + ["-n", quoted(ref.name), "top", "pods"]).joined(separator: " ")
        case .workload:
            guard let namespace = ref.namespace, let selector, !selector.isEmpty else { return nil }
            return (context + ["-n", quoted(namespace), "top", "pods", "-l", quoted(selector)]).joined(separator: " ")
        case .pod, .hpa, nil: return nil
        }
    }

    /// A pod's usage as its Metrics tab samples it:
    /// `kubectl --context C -n NS top pod POD --containers`.
    package static func top(context: String, namespace: String, pod: String) -> String {
        ["kubectl", "--context", quoted(context), "-n", quoted(namespace), "top", "pod", quoted(pod), "--containers"].joined(separator: " ")
    }

    /// A merged log as kubectl reads it: the pods a selector picks, every
    /// container, each line prefixed with its pod and container, at most
    /// `streams` at once.
    package static func mergedLogs(context: String, namespace: String, selector: String, streams: Int, since: KubeLogSince, timestamps: Bool) -> String {
        var words = ["kubectl", "--context", quoted(context), "-n", quoted(namespace), "logs", "-l", quoted(selector), "--all-containers", "--prefix"]
        words.append("--max-log-requests=\(streams)")
        if since != .all { words.append("--since=\(since.rawValue)") }
        if timestamps { words.append("--timestamps") }
        return words.joined(separator: " ")
    }

    /// What kubectl is told the kind is: the core group's short name (it
    /// wins in kubectl's lookup: `po`, `svc`, `cm`); a built-in group's
    /// short name or plural where no other kind served claims it
    /// (`deploy`, `cronjobs`); else `plural.group`, which can mean only
    /// one (`events.events.k8s.io` beside the core's events, every CRD's —
    /// `widgets.example.com`).
    package static func resource(_ kind: KubeResourceKind, in discovery: KubeDiscovery?) -> String {
        if kind.group.isEmpty { return kind.shortNames.first ?? kind.resource }
        guard KubeKindCatalog.isBuiltIn(group: kind.group) else { return kind.fullName }
        let others = (discovery?.kinds ?? []).filter { $0.fullName != kind.fullName }
        func claimed(_ name: String) -> Bool { others.contains { $0.resource == name || $0.singular == name || $0.shortNames.contains(name) } }
        if let short = kind.shortNames.first, !claimed(short) { return short }
        return claimed(kind.resource) ? kind.fullName : kind.resource
    }

    /// A word as zsh reads it back unchanged.
    package static func quoted(_ word: String) -> String {
        guard !word.isEmpty else { return "''" }
        let bare = word.unicodeScalars.allSatisfy { safe.contains($0) } && !word.hasPrefix("=") && !word.hasPrefix("-")
        if bare { return word }
        // A control character is never on the line raw (`ShellWord`).
        if ShellWord.hasControl(word) { return ShellWord.ansiC(word) }
        return "'" + word.replacingOccurrences(of: "'", with: "'\\''", options: .literal) + "'"
    }

    /// What stays bare: no glob, expansion, history, quote or separator character.
    private static let safe = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_./:@+,-=")
}
