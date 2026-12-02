import Foundation

/// One change in a namespace's feed (K8S-N5): what changed, when, and the
/// object it opens — by its Kind and name, looked up in the context's
/// discovery when pressed. Pure.
package struct KubeNamespaceChange: Identifiable, Equatable, Sendable {
    package enum Kind: String, Sendable {
        /// A workload's new template: a rollout (an image, its env…).
        case rollout
        /// A rollout restart (`restartedAt`).
        case restart
        case rollback
        /// A replica count changed, or a rollout's step.
        case scale
        /// A container started again after it ended.
        case podRestart
        case oomKill
        case helm
        /// An Argo CD or Flux object said it synced or reconciled.
        case gitOps
        case warning
    }

    package var id: String
    package var kind: Kind
    package var time: Date?
    package var approximate = false
    /// `deploy/web`, `pod/web-7d9`, `Kustomization apps`, `release web`.
    package var subject: String
    package var title: String
    package var detail: String?
    package var count = 1
    /// What a press opens: its Kind as the cluster names it and its name; nil, nothing.
    package var objectKind: String?
    package var objectName: String?
}

/// A namespace's changes as one feed, newest first (K8S-N5): its workloads'
/// rollouts, restarts, rollbacks and scaling — each workload's History,
/// `KubeTimeline.entries` — its containers that ended and started again
/// (OOMKilled said as such), its Helm releases' revisions, what its Argo CD
/// and Flux objects said, and its warnings. Only what happened since
/// `since`; at most `entryLimit`. Pure over what was read.
package enum KubeNamespaceChanges {
    /// What one read takes: each list bounded, as History's are.
    package static let replicaSetLimit = 200
    package static let revisionLimit = 200
    package static let eventLimit = 500
    package static let podLimit = 500
    package static let entryLimit = 200
    /// An answer read at most this big.
    package static let maxBytes = 16 << 20

    /// The windows offered: the last hour, six, a day.
    package static let windows: [TimeInterval] = [3600, 6 * 3600, 24 * 3600]

    package static func windowSaid(_ window: TimeInterval) -> String {
        window >= 24 * 3600 ? "24 h" : "\(Int(window / 3600)) h"
    }

    /// The kinds whose events are a GitOps tool's.
    package static let gitOpsKinds: Set<String> = ["Application", "ApplicationSet", "Kustomization", "HelmRelease", "GitRepository", "OCIRepository", "HelmChart"]

    package static func changes(
        replicaSets: [[String: Any]], controllerRevisions: [[String: Any]], events: [KubeEvent], pods: [[String: Any]], helm: [KubeHelmRecord],
        since: Date, limit: Int = entryLimit
    ) -> (changes: [KubeNamespaceChange], cut: Int) {
        var out: [KubeNamespaceChange] = []

        // Each workload's own History: its revisions, restarts, rollbacks, scaling.
        func workload(_ kind: String, short: String, _ name: String, _ revisions: [KubeTemplateRevision]) {
            let own = events.filter { !$0.isWarning && $0.objectKind == kind && $0.object == name }
            for entry in KubeTimeline.entries(revisions: revisions, helm: [], events: own, kind: kind, limit: Int.max).entries {
                let mapped: KubeNamespaceChange.Kind
                switch entry.kind {
                case .revision: mapped = .rollout
                case .restart: mapped = .restart
                case .rollback: mapped = .rollback
                case .scale: mapped = .scale
                case .helm, .warning, .update, .created: continue
                }
                out.append(
                    KubeNamespaceChange(
                        id: "\(short)/\(name)/\(entry.id)", kind: mapped, time: entry.time, approximate: entry.approximate, subject: "\(short)/\(name)",
                        title: entry.title, detail: entry.detail, count: entry.count, objectKind: kind, objectName: name))
            }
        }
        for (owner, items) in owned(replicaSets, by: ["Deployment"]) {
            workload("Deployment", short: "deploy", owner.name, items.compactMap(KubeTimeline.replicaSet))
        }
        for (owner, items) in owned(controllerRevisions, by: ["StatefulSet", "DaemonSet"]) {
            workload(owner.kind, short: owner.kind == "StatefulSet" ? "sts" : "ds", owner.name, items.compactMap(KubeTimeline.controllerRevision))
        }
        // A Deployment whose ReplicaSets weren't read still says it scaled.
        let seen = Set(owned(replicaSets, by: ["Deployment"]).map(\.0.name))
        for event in events where !event.isWarning && event.objectKind == "Deployment" && event.reason == "ScalingReplicaSet" && !seen.contains(event.object) {
            out.append(
                KubeNamespaceChange(
                    id: "event/\(event.id)", kind: .scale, time: event.last ?? event.first, subject: "deploy/\(event.object)", title: "Scaled",
                    detail: event.message, count: event.count, objectKind: "Deployment", objectName: event.object))
        }

        out += containerRestarts(pods)

        for record in helm {
            out.append(
                KubeNamespaceChange(
                    id: "helm/\(record.id)", kind: .helm, time: record.updated, subject: "release \(record.release)",
                    title: "Helm revision \(record.revision) · \(record.status)", detail: nil))
        }

        for event in events {
            let time = event.last ?? event.first
            let subject = event.object.isEmpty ? event.objectKind : "\(event.objectKind) \(event.object)"
            if event.isWarning {
                out.append(
                    KubeNamespaceChange(
                        id: "event/\(event.id)", kind: .warning, time: time, subject: Self.short(event.objectKind, event.object) ?? subject,
                        title: event.reason, detail: event.message, count: event.count, objectKind: event.objectKind.isEmpty ? nil : event.objectKind,
                        objectName: event.object.isEmpty ? nil : event.object))
            } else if gitOpsKinds.contains(event.objectKind) {
                out.append(
                    KubeNamespaceChange(
                        id: "event/\(event.id)", kind: .gitOps, time: time, subject: subject, title: event.reason, detail: event.message, count: event.count,
                        objectKind: event.objectKind, objectName: event.object))
            }
        }

        let recent = out.filter { ($0.time ?? .distantPast) >= since }
        let order: [KubeNamespaceChange.Kind] = [.helm, .gitOps, .rollback, .restart, .rollout, .scale, .oomKill, .podRestart, .warning]
        let newest = recent.enumerated().sorted { a, b in
            let (x, y) = (a.element.time ?? .distantPast, b.element.time ?? .distantPast)
            if x != y { return x > y }
            let (i, j) = (order.firstIndex(of: a.element.kind) ?? 0, order.firstIndex(of: b.element.kind) ?? 0)
            return i != j ? i < j : a.offset < b.offset
        }.map(\.element)
        return (Array(newest.prefix(limit)), max(0, newest.count - limit))
    }

    /// `pod/web-7d9`, `deploy/web`; nil for a Kind without kubectl's short word here.
    package static func short(_ kind: String, _ name: String) -> String? {
        guard !name.isEmpty else { return nil }
        switch kind {
        case "Pod": return "pod/\(name)"
        case "Deployment": return "deploy/\(name)"
        case "StatefulSet": return "sts/\(name)"
        case "DaemonSet": return "ds/\(name)"
        case "ReplicaSet": return "rs/\(name)"
        case "Job": return "job/\(name)"
        case "CronJob": return "cronjob/\(name)"
        case "Service": return "svc/\(name)"
        case "PersistentVolumeClaim": return "pvc/\(name)"
        case "HorizontalPodAutoscaler": return "hpa/\(name)"
        default: return nil
        }
    }

    /// Items by the owner of `kinds` their `ownerReferences` name (its controller first).
    private static func owned(_ items: [[String: Any]], by kinds: Set<String>) -> [(Owner, [[String: Any]])] {
        var groups: [Owner: [[String: Any]]] = [:]
        for item in items {
            let refs = (item["metadata"] as? [String: Any])?["ownerReferences"] as? [[String: Any]] ?? []
            let ref =
                refs.first { $0["controller"] as? Bool == true && kinds.contains($0["kind"] as? String ?? "") }
                ?? refs.first { kinds.contains($0["kind"] as? String ?? "") }
            guard let ref, let kind = ref["kind"] as? String, let name = ref["name"] as? String else { continue }
            groups[Owner(kind: kind, name: name), default: []].append(item)
        }
        return groups.sorted { ($0.key.kind, $0.key.name) < ($1.key.kind, $1.key.name) }.map { ($0.key, $0.value) }
    }

    private struct Owner: Hashable {
        var kind: String
        var name: String
    }

    /// Each container (an init container's too) that ended and started
    /// again: its last end, from its status — OOMKilled said as such.
    package static func containerRestarts(_ pods: [[String: Any]]) -> [KubeNamespaceChange] {
        var out: [KubeNamespaceChange] = []
        for pod in pods {
            guard let name = (pod["metadata"] as? [String: Any])?["name"] as? String else { continue }
            let status = pod["status"] as? [String: Any] ?? [:]
            let containers = (status["initContainerStatuses"] as? [[String: Any]] ?? []) + (status["containerStatuses"] as? [[String: Any]] ?? [])
            for container in containers {
                guard let terminated = (container["lastState"] as? [String: Any])?["terminated"] as? [String: Any] else { continue }
                let restarts = KubeRollout.int(container["restartCount"]) ?? 0
                guard restarts > 0 else { continue }
                let reason = terminated["reason"] as? String ?? "Ended"
                let containerName = container["name"] as? String ?? "?"
                let exit = KubeRollout.int(terminated["exitCode"])
                let time = (terminated["finishedAt"] as? String).flatMap(KubeGitOpsTime.date)
                out.append(
                    KubeNamespaceChange(
                        id: "pod/\(name)/\(containerName)/\(restarts)", kind: reason == "OOMKilled" ? .oomKill : .podRestart, time: time,
                        subject: "pod/\(name)", title: reason == "OOMKilled" ? "OOMKilled: \(containerName)" : "Restarted: \(containerName) (\(reason))",
                        detail: "\(restarts) restart\(restarts == 1 ? "" : "s")" + (exit.map { ", exit code \($0)" } ?? ""), objectKind: "Pod",
                        objectName: name))
            }
        }
        return out
    }

    /// Whether a list had more than was read (its `continue`).
    package static func more(_ body: Data) -> Bool { items(body).more }

    /// A list's items, and whether it had more than was read.
    package static func items(_ body: Data) -> (items: [[String: Any]], more: Bool) {
        guard let list = try? JSONSerialization.jsonObject(with: body) as? [String: Any] else { return ([], false) }
        let more = ((list["metadata"] as? [String: Any])?["continue"] as? String).map { !$0.isEmpty } ?? false
        return (list["items"] as? [[String: Any]] ?? [], more)
    }
}
