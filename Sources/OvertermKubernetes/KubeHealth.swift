import Foundation

/// Health checks at a glance (docs/design/kubernetes/analysis.md, 3.9;
/// Popeye's lint, Argo's health): pure rules over objects already read, each
/// finding a code and a plain sentence about one object. Nothing here reads,
/// writes or installs anything.
///
/// - **One object** (`object`): its containers — no readiness or liveness
///   probe, no requests, no limits, an image on `:latest` or untagged —
///   checked where they are written (a workload's template, a CronJob's, a
///   pod whose owner's own checks don't cover it), so a Deployment's fifty
///   pods are one finding; a pod's
///   restarts in the last hour and a pod `Pending` for more than a minute; a
///   PodDisruptionBudget that allows no disruption; an HPA at its maximum; a
///   ResourceQuota a resource of which is used up (K403), by its own status; a
///   custom resource whose `Ready` condition is False (Flux, cert-manager…);
///   an Argo CD Application Failed (K602), or drifted or stuck (K603), by
///   the GitOps section's own ladder (`KubeGitOpsLadder`).
/// - **What needs another object** (`related`): a Service selecting no pod;
///   an Ingress sending to a Service that isn't there, or to a port it hasn't;
///   a CronJob whose newest finished runs (its Jobs) failed (K503).
///   Said only when the list it needs was read whole.
package enum KubeHealth {
    /// A check: its code, how bad, what it is called.
    package enum Check: String, CaseIterable, Equatable, Hashable, Sendable {
        case noReadinessProbe = "K101"
        case noLivenessProbe = "K102"
        case noRequests = "K103"
        case noLimits = "K104"
        case latestImage = "K105"
        case serviceSelectsNone = "K201"
        case ingressMissingService = "K301"
        case ingressMissingPort = "K302"
        case pdbNoDisruption = "K401"
        case hpaAtMax = "K402"
        case quotaExhausted = "K403"
        case recentRestarts = "K501"
        case pendingLong = "K502"
        case cronJobFailing = "K503"
        case notReady = "K601"
        case argoDegraded = "K602"
        case argoOutOfSync = "K603"

        package var code: String { rawValue }

        package var severity: Severity {
            switch self {
            case .serviceSelectsNone, .ingressMissingService, .ingressMissingPort, .quotaExhausted, .recentRestarts, .pendingLong, .cronJobFailing, .notReady,
                .argoDegraded:
                .error
            default: .warning
            }
        }

        package var title: String {
            switch self {
            case .noReadinessProbe: "No readiness probe"
            case .noLivenessProbe: "No liveness probe"
            case .noRequests: "No resource requests"
            case .noLimits: "No resource limits"
            case .latestImage: "Image on :latest"
            case .serviceSelectsNone: "Service selects no pod"
            case .ingressMissingService: "Ingress to a missing Service"
            case .ingressMissingPort: "Ingress to a missing port"
            case .pdbNoDisruption: "Budget allows no disruption"
            case .hpaAtMax: "Autoscaler at its maximum"
            case .quotaExhausted: "Quota exhausted"
            case .recentRestarts: "Restarted in the last hour"
            case .pendingLong: "Pending for over a minute"
            case .cronJobFailing: "Its last runs failed"
            case .notReady: "Not ready"
            case .argoDegraded: "Argo CD: failed"
            case .argoOutOfSync: "Argo CD: drifted or stuck"
            }
        }
    }

    package enum Severity: Int, Comparable, Sendable {
        case warning = 1
        case error = 2

        package static func < (lhs: Severity, rhs: Severity) -> Bool { lhs.rawValue < rhs.rawValue }
    }

    /// The object a finding is about: enough to link to it.
    package struct Subject: Hashable, Sendable {
        package var apiVersion: String
        package var kind: String
        package var namespace: String?
        package var name: String

        package init(apiVersion: String, kind: String, namespace: String?, name: String) {
            self.apiVersion = apiVersion
            self.kind = kind
            self.namespace = namespace
            self.name = name
        }

        package var link: KubeLink { KubeLink(apiVersion: apiVersion, kind: kind, namespace: namespace, name: name) }
        /// `deployment/web`.
        package var said: String { "\(kind.lowercased())/\(name)" }
        package var group: String { apiVersion.contains("/") ? String(apiVersion.split(separator: "/").first ?? "") : "" }
    }

    package struct Finding: Equatable, Hashable, Sendable, Identifiable {
        package var check: Check
        package var subject: Subject
        /// A plain sentence: `container web has no readiness probe`.
        package var sentence: String
        /// A Flux object's K601 that the GitOps section calls Failed: its
        /// own Ready False — not a generation it hasn't looked at yet
        /// (Progressing, then Unknown), nor a source or dependency that
        /// isn't ready (Blocked). What the health card's GitOps line counts.
        package var fluxFailing = false

        package init(check: Check, subject: Subject, sentence: String, fluxFailing: Bool = false) {
            self.check = check
            self.subject = subject
            self.sentence = sentence
            self.fluxFailing = fluxFailing
        }

        package var id: String { [check.code, subject.namespace ?? "", subject.kind, subject.name, sentence].joined(separator: "\u{0}") }
        package var severity: Severity { check.severity }

        /// Worst first, then by code, then by object.
        package static func ordered(_ a: Finding, _ b: Finding) -> Bool {
            if a.severity != b.severity { return a.severity > b.severity }
            if a.check.code != b.check.code { return a.check.code < b.check.code }
            if (a.subject.namespace ?? "") != (b.subject.namespace ?? "") { return (a.subject.namespace ?? "") < (b.subject.namespace ?? "") }
            if a.subject.said != b.subject.said { return a.subject.said < b.subject.said }
            return a.sentence < b.sentence
        }
    }

    /// How recent a restart must be to count.
    package static let restartWindow: TimeInterval = 3600
    /// How long a pod may be Pending before it is said.
    package static let pendingAfter: TimeInterval = 60

    /// The groups Kubernetes itself serves: a `Ready` False there is the
    /// kind's own business (a pod's is its containers', said otherwise).
    package static let builtinGroups: Set<String> = [
        "", "apps", "batch", "policy", "autoscaling", "networking.k8s.io", "rbac.authorization.k8s.io", "storage.k8s.io", "discovery.k8s.io",
        "events.k8s.io", "apiextensions.k8s.io", "admissionregistration.k8s.io", "coordination.k8s.io", "node.k8s.io", "scheduling.k8s.io",
        "certificates.k8s.io", "flowcontrol.apiserver.k8s.io", "apiregistration.k8s.io", "metrics.k8s.io", "resource.k8s.io",
    ]

    // MARK: One object

    /// A controller as an object's `ownerReferences` name it.
    package struct Owner: Hashable, Sendable {
        package var group: String
        package var kind: String
        package var namespace: String?
        package var name: String

        /// Of an object's metadata: its controller, if it has one.
        package static func controller(of metadata: [String: Any]) -> Owner? {
            guard let reference = (metadata["ownerReferences"] as? [[String: Any]] ?? []).first(where: { $0["controller"] as? Bool == true }) else {
                return nil
            }
            let apiVersion = reference["apiVersion"] as? String ?? ""
            return Owner(
                group: apiVersion.contains("/") ? String(apiVersion.split(separator: "/").first ?? "") : "", kind: reference["kind"] as? String ?? "",
                namespace: metadata["namespace"] as? String, name: reference["name"] as? String ?? "")
        }

        /// The object itself, as the owner its own children name.
        package static func of(_ object: [String: Any]) -> Owner {
            let metadata = object["metadata"] as? [String: Any] ?? [:]
            let apiVersion = object["apiVersion"] as? String ?? ""
            return Owner(
                group: apiVersion.contains("/") ? String(apiVersion.split(separator: "/").first ?? "") : "", kind: object["kind"] as? String ?? "",
                namespace: metadata["namespace"] as? String, name: metadata["name"] as? String ?? "")
        }
    }

    /// The kinds whose own checks cover the containers of what they own:
    /// a Deployment its ReplicaSets', a ReplicaSet, StatefulSet or DaemonSet
    /// its pods', a CronJob its Jobs', a Job its pods'. A pod (or a
    /// ReplicaSet, a Job) owned by anything else — an Argo Rollout, a
    /// StrimziPodSet, an operator — has its own containers checked.
    package static func covers(_ owner: Owner) -> Bool {
        switch (owner.group, owner.kind) {
        case ("apps", "Deployment"), ("apps", "ReplicaSet"), ("apps", "StatefulSet"), ("apps", "DaemonSet"), ("batch", "CronJob"), ("batch", "Job"):
            true
        default:
            false
        }
    }

    /// What one object, as its GET answers it, says of itself. `covered`:
    /// whether its controller's checks cover its containers — alone (a
    /// detail), any kind that has them (`covers`); in a report, only one
    /// that was read and checked.
    package static func object(_ object: [String: Any], now: Date = Date(), covered: (Owner) -> Bool = covers) -> [Finding] {
        let kind = object["kind"] as? String ?? ""
        let apiVersion = object["apiVersion"] as? String ?? ""
        let metadata = object["metadata"] as? [String: Any] ?? [:]
        let subject = Subject(apiVersion: apiVersion, kind: kind, namespace: metadata["namespace"] as? String, name: metadata["name"] as? String ?? "")
        let group = subject.group
        let spec = object["spec"] as? [String: Any] ?? [:]
        var found: [Finding] = []
        switch (group, kind) {
        case ("", "Pod"):
            if !isCovered(metadata, covered) {
                found += containers(spec, subject: subject, probes: (spec["restartPolicy"] as? String ?? "Always") == "Always")
            }
            found += restarts(object, subject: subject, now: now)
            if let pending = pending(object, subject: subject, now: now) { found.append(pending) }
        case ("apps", "Deployment"), ("apps", "StatefulSet"), ("apps", "DaemonSet"):
            found += containers((spec["template"] as? [String: Any])?["spec"] as? [String: Any] ?? [:], subject: subject, probes: true)
        case ("apps", "ReplicaSet"):
            if !isCovered(metadata, covered) {
                found += containers((spec["template"] as? [String: Any])?["spec"] as? [String: Any] ?? [:], subject: subject, probes: true)
            }
        case ("batch", "Job"):
            if !isCovered(metadata, covered) {
                found += containers((spec["template"] as? [String: Any])?["spec"] as? [String: Any] ?? [:], subject: subject, probes: false)
            }
        case ("batch", "CronJob"):
            let template = ((spec["jobTemplate"] as? [String: Any])?["spec"] as? [String: Any])?["template"] as? [String: Any]
            found += containers(template?["spec"] as? [String: Any] ?? [:], subject: subject, probes: false)
        case ("policy", "PodDisruptionBudget"):
            let status = object["status"] as? [String: Any] ?? [:]
            if let allowed = KubeRollout.int(status["disruptionsAllowed"]), allowed == 0, let expected = KubeRollout.int(status["expectedPods"]), expected > 0 {
                let healthy = KubeRollout.int(status["currentHealthy"]).map { ", \($0) of \(expected) pods healthy" } ?? ""
                found.append(Finding(check: .pdbNoDisruption, subject: subject, sentence: "allows no disruption\(healthy): a node can't be drained"))
            }
        case ("", "ResourceQuota"):
            // Its own status's counts (K8S-G8): a resource at its hard limit
            // refuses whatever needs more of it.
            let exhausted = KubeQuotaLine.lines(object).filter(\.exhausted)
            if !exhausted.isEmpty {
                let said = exhausted.map { "\($0.resource) \($0.used ?? "") of \($0.hard)" }.joined(separator: ", ")
                found.append(Finding(check: .quotaExhausted, subject: subject, sentence: "exhausted: \(said) — what needs more is refused"))
            }
        case ("autoscaling", "HorizontalPodAutoscaler"):
            let status = object["status"] as? [String: Any] ?? [:]
            if let max = KubeRollout.int(spec["maxReplicas"]), max > 0, let current = KubeRollout.int(status["currentReplicas"]), current >= max {
                found.append(Finding(check: .hpaAtMax, subject: subject, sentence: "at its maximum: \(current) of \(max) replicas, it can't scale further"))
            }
        case ("argoproj.io", "Application"):
            // The section's ladder (gitops.md, 2.3): Failed is K602; Drift
            // and Stuck K603 — an OutOfSync auto-sync is fixing isn't said.
            if let summary = KubeGitOpsSummary.object(object, readAt: now) {
                let verdict = KubeGitOpsLadder.evaluate(summary, now: now)
                switch verdict.state {
                case .failed: found.append(Finding(check: .argoDegraded, subject: subject, sentence: "Failed: \(verdict.why)"))
                case .drift, .stuck: found.append(Finding(check: .argoOutOfSync, subject: subject, sentence: "\(verdict.state.word): \(verdict.why)"))
                default: break
                }
            }
        default:
            break
        }
        if let lag = fluxGenerationLag(object, group: group) {
            // Flux's Ready is about an older spec: not yet looked at, whatever it says.
            let before = readyFalse(object).map { $0.isEmpty ? "; its last Ready was False" : "; its last Ready was False: \($0)" } ?? ""
            found.append(
                Finding(
                    check: .notReady, subject: subject,
                    sentence: "Flux hasn't looked at its latest change yet (generation \(lag.generation), last looked at \(lag.observed))\(before)"))
        } else if !builtinGroups.contains(group), let ready = readyFalse(object) {
            let blocked = ["DependencyNotReady", "ArtifactFailed"].contains(readyReason(object) ?? "")
            found.append(
                Finding(
                    check: .notReady, subject: subject, sentence: "its Ready condition is False" + (ready.isEmpty ? "" : ": \(ready)"),
                    fluxFailing: group.hasSuffix(".toolkit.fluxcd.io") && !blocked))
        }
        return found.sorted(by: Finding.ordered)
    }

    /// Owned by a controller whose checks cover its containers.
    private static func isCovered(_ metadata: [String: Any], _ covered: (Owner) -> Bool) -> Bool {
        Owner.controller(of: metadata).map(covered) ?? false
    }

    /// A pod spec's containers, each check once a container. `probes`: only
    /// for what runs on (a Job's pods end — no probe is wanted there).
    package static func containers(_ spec: [String: Any], subject: Subject, probes: Bool) -> [Finding] {
        var found: [Finding] = []
        for container in spec["containers"] as? [[String: Any]] ?? [] {
            let name = container["name"] as? String ?? "?"
            let says = "container \(name)"
            if probes {
                if container["readinessProbe"] == nil {
                    found.append(Finding(check: .noReadinessProbe, subject: subject, sentence: "\(says) has no readiness probe: it gets traffic before it is ready"))
                }
                if container["livenessProbe"] == nil {
                    found.append(Finding(check: .noLivenessProbe, subject: subject, sentence: "\(says) has no liveness probe: a hung process isn't restarted"))
                }
            }
            let resources = container["resources"] as? [String: Any] ?? [:]
            if (resources["requests"] as? [String: Any] ?? [:]).isEmpty {
                found.append(Finding(check: .noRequests, subject: subject, sentence: "\(says) requests no CPU or memory: the scheduler can't place it well"))
            }
            if (resources["limits"] as? [String: Any] ?? [:]).isEmpty {
                found.append(Finding(check: .noLimits, subject: subject, sentence: "\(says) has no limits: it can take its node's memory"))
            }
            if let image = container["image"] as? String, isLatest(image) {
                found.append(Finding(check: .latestImage, subject: subject, sentence: "\(says) runs \(image): not a version, so a restart may run another"))
            }
        }
        return found
    }

    /// `nginx`, `nginx:latest`, `registry:5000/app:latest` — not `app@sha256:…`
    /// or `registry:5000/app` with a tag.
    package static func isLatest(_ image: String) -> Bool {
        if image.contains("@") { return false }
        let last = image.split(separator: "/").last.map(String.init) ?? image
        guard let colon = last.lastIndex(of: ":") else { return true }
        return last[last.index(after: colon)...] == "latest"
    }

    /// Each container restarted in the last hour: its last termination's
    /// end, else — no end said — when it started running again.
    package static func restarts(_ pod: [String: Any], subject: Subject, now: Date) -> [Finding] {
        let status = pod["status"] as? [String: Any] ?? [:]
        var found: [Finding] = []
        for item in (status["initContainerStatuses"] as? [[String: Any]] ?? []) + (status["containerStatuses"] as? [[String: Any]] ?? []) {
            guard let count = KubeRollout.int(item["restartCount"]), count > 0 else { continue }
            let terminated = (item["lastState"] as? [String: Any])?["terminated"] as? [String: Any]
            let running = (item["state"] as? [String: Any])?["running"] as? [String: Any]
            let when = (terminated?["finishedAt"] as? String).flatMap(KubeTime.date) ?? (running?["startedAt"] as? String).flatMap(KubeTime.date)
            guard let when, now.timeIntervalSince(when) <= restartWindow else { continue }
            let reason = (terminated?["reason"] as? String).map { ", last \($0)" } ?? ""
            found.append(
                Finding(
                    check: .recentRestarts, subject: subject,
                    sentence:
                        "container \(item["name"] as? String ?? "?") restarted \(count) time\(count == 1 ? "" : "s")\(reason), the last \(KubeAge.format(max(0, now.timeIntervalSince(when)))) ago"))
        }
        return found
    }

    /// Pending for more than `pendingAfter`: since it was made, with the
    /// scheduler's word when it has one.
    package static func pending(_ pod: [String: Any], subject: Subject, now: Date) -> Finding? {
        let status = pod["status"] as? [String: Any] ?? [:]
        guard status["phase"] as? String == "Pending",
            let created = ((pod["metadata"] as? [String: Any])?["creationTimestamp"] as? String).flatMap(KubeTime.date),
            now.timeIntervalSince(created) > pendingAfter
        else { return nil }
        let scheduled = (status["conditions"] as? [[String: Any]] ?? []).first { $0["type"] as? String == "PodScheduled" && $0["status"] as? String == "False" }
        let why = (scheduled?["message"] as? String ?? scheduled?["reason"] as? String).map { ": \($0)" } ?? ""
        return Finding(check: .pendingLong, subject: subject, sentence: "Pending for \(KubeAge.format(now.timeIntervalSince(created)))\(why)")
    }

    /// A Flux object (`*.toolkit.fluxcd.io`) whose `status.observedGeneration`
    /// is behind `metadata.generation`: its conditions are about an older
    /// spec — Flux is healthy only with Ready True *and* the two equal. Not
    /// for other groups (cert-manager keeps `observedGeneration` per
    /// condition), nor a suspended object (Flux looks at nothing then), nor
    /// one that says no `observedGeneration`, or Flux's `-1` before its
    /// first reconcile (not yet reconciled at all — its Ready says so). One read can't time the lag: no "after a minute".
    package static func fluxGenerationLag(_ object: [String: Any], group: String) -> (generation: Int, observed: Int)? {
        guard group.hasSuffix(".toolkit.fluxcd.io") else { return nil }
        if (object["spec"] as? [String: Any])?["suspend"] as? Bool == true { return nil }
        guard let generation = KubeRollout.int((object["metadata"] as? [String: Any])?["generation"]),
            let observed = KubeRollout.int((object["status"] as? [String: Any])?["observedGeneration"]), observed >= 0, observed < generation
        else { return nil }
        return (generation, observed)
    }

    /// A `Ready` condition's reason, whatever its status.
    package static func readyReason(_ object: [String: Any]) -> String? {
        let conditions = (object["status"] as? [String: Any])?["conditions"] as? [[String: Any]] ?? []
        return conditions.first { $0["type"] as? String == "Ready" }?["reason"] as? String
    }

    /// A `Ready` condition False: its reason and message; nil when there is
    /// none, or it isn't False.
    package static func readyFalse(_ object: [String: Any]) -> String? {
        let conditions = (object["status"] as? [String: Any])?["conditions"] as? [[String: Any]] ?? []
        guard let ready = conditions.first(where: { $0["type"] as? String == "Ready" }), ready["status"] as? String == "False" else { return nil }
        // The detail's object comes as it is, `kept`'s messages are cut already.
        let message = (ready["message"] as? String).map(cutAtManifest)
        return [ready["reason"] as? String, message].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " — ")
    }

    // MARK: What needs another object

    /// A Service's selector against the pods read: one that picks none.
    /// `pods` must be the namespace's every pod (or every one its selector
    /// picks) — a cut list says nothing.
    package static func serviceSelection(_ service: [String: Any], pods: [[String: Any]]) -> Finding? {
        let spec = service["spec"] as? [String: Any] ?? [:]
        guard spec["type"] as? String != "ExternalName", let selector = spec["selector"] as? [String: String], !selector.isEmpty else { return nil }
        let metadata = service["metadata"] as? [String: Any] ?? [:]
        let namespace = metadata["namespace"] as? String
        let inNamespace = pods.filter { (($0["metadata"] as? [String: Any])?["namespace"] as? String) == namespace || namespace == nil }
        guard !inNamespace.contains(where: { KubeTree.matches(selector, $0) }) else { return nil }
        let words = selector.keys.sorted().map { "\($0)=\(selector[$0]!)" }.joined(separator: ",")
        return Finding(
            check: .serviceSelectsNone, subject: Subject(apiVersion: "v1", kind: "Service", namespace: namespace, name: metadata["name"] as? String ?? ""),
            sentence: "selects no pod (\(words)): nothing answers it")
    }

    /// An Ingress's backends against the Services read: one missing, or
    /// without the port it is sent to. `services` must be the namespace's every one.
    package static func ingressBackends(_ ingress: [String: Any], services: [[String: Any]]) -> [Finding] {
        let metadata = ingress["metadata"] as? [String: Any] ?? [:]
        let namespace = metadata["namespace"] as? String
        let subject = Subject(
            apiVersion: ingress["apiVersion"] as? String ?? "networking.k8s.io/v1", kind: "Ingress", namespace: namespace, name: metadata["name"] as? String ?? "")
        var byName: [String: [String: Any]] = [:]
        for service in services {
            let meta = service["metadata"] as? [String: Any] ?? [:]
            guard namespace == nil || meta["namespace"] as? String == namespace || meta["namespace"] == nil else { continue }
            byName[meta["name"] as? String ?? ""] = service
        }
        var found: [Finding] = []
        var said: Set<String> = []
        for backend in KubeTree.ingressBackends(ingress) {
            guard let service = byName[backend.service] else {
                if said.insert("svc:\(backend.service)").inserted {
                    found.append(Finding(check: .ingressMissingService, subject: subject, sentence: "sends \(backend.said) to Service \(backend.service), which isn't there"))
                }
                continue
            }
            if let port = backend.port, !KubeTree.hasPort(service, port), said.insert("port:\(backend.service):\(port)").inserted {
                found.append(Finding(check: .ingressMissingPort, subject: subject, sentence: "sends \(backend.said) to Service \(backend.service), which has no port \(port)"))
            }
        }
        return found
    }

    /// A detail's tree read what its root's relations need: a Service's
    /// pods (by its selector), an Ingress's Services. Said only from a list
    /// read whole.
    package static func related(_ root: KubeTree.Root, read: KubeTreeRead) -> [Finding] {
        let object = read.rootObject
        switch root {
        case .service:
            guard let pods = read.list(.pods), pods.complete else { return [] }
            return serviceSelection(object, pods: pods.items).map { [$0] } ?? []
        case .ingress:
            guard let services = read.list(.services), services.complete else { return [] }
            return ingressBackends(object, services: services.items)
        case .cronJob:
            // A Job missing from a list cut short could be its newest run.
            guard let jobs = read.list(.jobs), jobs.complete else { return [] }
            return KubeCronJobRuns.finding(object, runs: KubeCronJobRuns.runs(of: object, jobs: jobs.items)).map { [$0] } ?? []
        default:
            return []
        }
    }

    // MARK: A namespace

    /// A list the namespace's checks read: where, how many at most.
    package struct Read: Equatable, Hashable, Sendable {
        package var group: String
        package var resource: String
        package var limit: Int

        package var fullName: String { group.isEmpty ? resource : "\(resource).\(group)" }
    }

    package static let podLimit = 200
    package static let listLimit = 500

    /// Every list the checks use, in the order read — pods, the workloads
    /// (ReplicaSets and Jobs too: what owns a pod must be read for its
    /// containers to be left to it), what routes to them, the budgets and
    /// autoscalers and quotas, then the GitOps and certificate resources a context may
    /// serve. Never a Secret or a ConfigMap.
    package static let reads: [Read] = [
        Read(group: "", resource: "pods", limit: podLimit),
        Read(group: "apps", resource: "deployments", limit: listLimit),
        Read(group: "apps", resource: "statefulsets", limit: listLimit),
        Read(group: "apps", resource: "daemonsets", limit: listLimit),
        Read(group: "batch", resource: "cronjobs", limit: listLimit),
        Read(group: "apps", resource: "replicasets", limit: listLimit),
        Read(group: "batch", resource: "jobs", limit: listLimit),
        Read(group: "", resource: "services", limit: listLimit),
        Read(group: "networking.k8s.io", resource: "ingresses", limit: listLimit),
        Read(group: "policy", resource: "poddisruptionbudgets", limit: listLimit),
        Read(group: "autoscaling", resource: "horizontalpodautoscalers", limit: listLimit),
        Read(group: "", resource: "resourcequotas", limit: listLimit),
        Read(group: "argoproj.io", resource: "applications", limit: listLimit),
        Read(group: "kustomize.toolkit.fluxcd.io", resource: "kustomizations", limit: listLimit),
        Read(group: "helm.toolkit.fluxcd.io", resource: "helmreleases", limit: listLimit),
        Read(group: "source.toolkit.fluxcd.io", resource: "gitrepositories", limit: listLimit),
        Read(group: "cert-manager.io", resource: "certificates", limit: listLimit),
    ]

    /// What of a listed object is kept for the checks: never what may
    /// carry a secret — env values (their names stay), Helm values (a Flux
    /// HelmRelease's, an Argo Application's), kubectl's last-applied copy
    /// of the whole object, managedFields, a URL's userinfo (a source's
    /// `repoURL: https://bot:token@…`, and its status copies), a message's
    /// quoted manifest (gitops.md, 5.3, step 1). Dropped as each list is decoded.
    package static func kept(_ object: [String: Any]) -> [String: Any] {
        var object = object
        if var metadata = object["metadata"] as? [String: Any] {
            metadata["managedFields"] = nil
            if var annotations = metadata["annotations"] as? [String: Any] {
                annotations["kubectl.kubernetes.io/last-applied-configuration"] = nil
                metadata["annotations"] = annotations
            }
            object["metadata"] = metadata
        }
        if let spec = object["spec"] as? [String: Any] { object["spec"] = scrubbed(spec) }
        // Argo CD copies the whole source — Helm values, parameters — into
        // status (`sync.comparedTo`, `history[]`, `operationState`), and an
        // operation may carry raw manifests: status is scrubbed the same way.
        if let status = object["status"] as? [String: Any] { object["status"] = scrubbed(status) }
        return object
    }

    /// Keys whose whole value may hold a secret, wherever they are: Helm
    /// values (both tools'), Argo's parameters, jsonnet's `extVars` and
    /// `tlas`, every kind of patch, Flux's `postBuild.substitute`, an
    /// ApplicationSet generator's `elements`, an operation's raw
    /// `manifests`, a Secret's or ConfigMap's data.
    package static let secretKeys: Set<String> = [
        "values", "valuesObject", "valuesFrom", "parameters", "fileParameters", "data", "stringData", "extVars", "tlas", "patches",
        "patchesStrategicMerge", "patchesJson6902", "substitute", "elements", "manifests",
    ]

    private static func scrubbed(_ value: Any) -> Any {
        if let dict = value as? [String: Any] {
            var out: [String: Any] = [:]
            for (key, inner) in dict where !secretKeys.contains(key) {
                if key == "message", let message = inner as? String {
                    out[key] = GitRemoteURL.stripUserinfo(inText: cutAtManifest(message))
                } else if key == "env", let entries = inner as? [[String: Any]] {
                    out[key] = entries.map { entry in
                        var entry = entry
                        if entry["value"] != nil { entry["value"] = "" }
                        return entry
                    }
                } else {
                    out[key] = scrubbed(inner)
                }
            }
            return out
        }
        if let array = value as? [Any] { return array.map(scrubbed) }
        if let string = value as? String { return GitRemoteURL.stripUserinfo(inText: string) }
        return value
    }

    /// Where a message begins to quote a manifest: a line that starts with
    /// one of its fields (a list's item too: `- apiVersion: v1`) or is a
    /// `---` marker — a line's end written out (`\n`) counts, for YAML
    /// inside a string —, one of the fields as JSON, its quotes escaped or
    /// not (kubectl's `error when applying patch:` and the patch), one with
    /// something in it as Go prints an object (`data:map[pin:…]`), or the
    /// piece of JSON an older decoder quotes around what it couldn't read.
    /// The groups are what a cell asks for (`cellCutAtManifest`): `line`, a
    /// field that begins one; `under`, `object` and `map`, that it has
    /// something under it; `bytes`, the decoder's.
    private static let manifestStart: NSRegularExpression = {
        let field = "(?:apiVersion|kind|data|stringData|binaryData|metadata)"
        let line = #"(?:^|\\r\\n|\\r|\\n)[ \t]*"#
        let end = #"(?:[\r\n\u0085\u2028\u2029]|\\r\\n|\\r|\\n)"#
        let full = #"\{\s*+[^\}\s]"#
        let map = #"map\[[^\]]"#
        let yaml = "\(line)(?:-[ \\t]+)?(?<line>\(field)):(?<under>[ \\t]*(?:\(end)|\(full)))?|\(line)---"
        let json = #"(?:\{\s{0,64})?\\{0,7}""# + field + #"\\{0,7}"\s{0,64}:"# + "(?<object>\\s*+(?:\(full)|\(map)))?"
        let go = "(?<![A-Za-z0-9_])\(field):(?<map>\(map))"
        let decoder = "(?<bytes>error found in #[0-9]+ byte of)"
        // A pattern of ours, compiled by the tests.
        return try! NSRegularExpression(pattern: "\(yaml)|\(json)|\(go)|\(decoder)", options: .anchorsMatchLines)
    }()

    /// A message up to where it begins to quote a manifest, then "…
    /// manifest omitted": a BuildFailed, a failed apply or a sync's error
    /// quotes it whole, a Secret's too.
    package static func cutAtManifest(_ message: String) -> String {
        guard let start = manifestStart.firstMatch(in: message, range: NSRange(location: 0, length: message.utf16.count)) else { return message }
        return cut(message, at: start.range.location)
    }

    private static func cut(_ text: String, at start: Int) -> String {
        let before = (text as NSString).substring(to: start).trimmingCharacters(in: .whitespacesAndNewlines)
        return before.isEmpty ? "… manifest omitted" : before + " … manifest omitted"
    }

    /// A list's cell up to where it surely quotes a manifest; nil for one
    /// that stays. A message loses a few words at worst, but a cell may be
    /// anything — `data: 3 keys`, or a reference to an object, whose JSON
    /// has a `kind` too — and is there to be read. So it takes a field with
    /// something under it, two fields that each begin a line, or the
    /// decoder's piece of JSON.
    package static func cellCutAtManifest(_ cell: String) -> String? {
        guard mayQuoteManifest(cell) else { return nil }
        let text = cell as NSString
        var start: Int?
        var first: String?
        var isSure = false
        manifestStart.enumerateMatches(in: cell, range: NSRange(location: 0, length: text.length)) { match, _, stop in
            guard let match else { return }
            if start == nil { start = match.range.location }
            isSure = ["under", "object", "map", "bytes"].contains { match.range(withName: $0).location != NSNotFound }
            let line = match.range(withName: "line")
            if line.location != NSNotFound {
                let field = text.substring(with: line)
                if let first, first != field { isSure = true }
                first = first ?? field
            }
            if isSure { stop.pointee = true }
        }
        guard isSure, let start else { return nil }
        return cut(cell, at: start)
    }

    /// Whether a list's cell may quote a manifest at all, by the characters
    /// that none does without: ten thousand rows have few that do.
    private static func mayQuoteManifest(_ cell: String) -> Bool {
        cell.utf8.contains { byte in
            switch byte {
            // U+0085 and U+2028 end a line too: C2 85, E2 80 A8.
            case 0x0A, 0x0D, UInt8(ascii: "\""), UInt8(ascii: "\\"), UInt8(ascii: "#"), UInt8(ascii: "["), UInt8(ascii: "{"), 0xC2, 0xE2: true
            default: false
            }
        }
    }

    /// What the checks read: each list's objects (in its kind: a list's
    /// items carry none), whether it was all of them, and what couldn't be read.
    package struct Lists: @unchecked Sendable {
        package struct List {
            package var items: [[String: Any]]
            package var complete: Bool
        }

        package private(set) var lists: [String: List] = [:]
        package var notes: [String] = []
        /// The lists that a namespace (or more) couldn't give: refused, or not JSON.
        package private(set) var failed: Set<String> = []

        package init() {}

        /// One list's answer: its objects, each given its kind and version —
        /// those of `scope`'s namespaces (a list across the cluster for
        /// more than the cap), added to the kind's others (one a namespace).
        package mutating func add(_ read: Read, kind: String, apiVersion: String, body: Data, place: String, scope: KubeScope = .all) {
            guard let list = try? JSONSerialization.jsonObject(with: body) as? [String: Any] else {
                notes.append("The \(read.fullName) list couldn't be read: the answer isn't JSON.")
                failed.insert(read.fullName)
                return
            }
            let more = ((list["metadata"] as? [String: Any])?["continue"] as? String).map { !$0.isEmpty } ?? false
            if more { notes.append("More than \(read.limit) \(read.fullName) in \(place): only \(read.limit) were checked.") }
            let items = (list["items"] as? [[String: Any]] ?? []).compactMap { item -> [String: Any]? in
                guard scope.includes((item["metadata"] as? [String: Any])?["namespace"] as? String) else { return nil }
                var item = KubeHealth.kept(item)
                if item["kind"] == nil { item["kind"] = kind }
                if item["apiVersion"] == nil { item["apiVersion"] = apiVersion }
                return item
            }
            if let old = lists[read.fullName] {
                lists[read.fullName] = List(items: old.items + items, complete: old.complete && !more)
            } else {
                lists[read.fullName] = List(items: items, complete: !more)
            }
        }

        package mutating func failed(_ read: Read, _ reason: String, place: String) {
            notes.append("The \(read.fullName) in \(place) couldn't be listed: \(reason)")
            failed.insert(read.fullName)
        }

        package func list(_ fullName: String) -> List? { lists[fullName] }
        /// Read, and read whole: every namespace answered, none cut at its limit.
        package func whole(_ fullName: String) -> Bool { lists[fullName]?.complete == true && !failed.contains(fullName) }
        /// Not read at all: not served (a CRD not installed), not asked.
        package func absent(_ fullName: String) -> Bool { lists[fullName] == nil && !failed.contains(fullName) }
        package var read: Int { lists.count }
        package var objects: Int { lists.values.reduce(0) { $0 + $1.items.count } }
    }

    /// What a namespace's (or every namespace's) checks found.
    package struct Report: Equatable, Sendable {
        package var findings: [Finding] = []
        /// How many objects were checked, and what wasn't read.
        package var checked = 0
        package var notes: [String] = []
        /// The checks that ran over lists read whole — what found nothing
        /// among them passes; one over a list refused, cut short or never
        /// read says nothing (`KubeHealth.ran`).
        package var ran: Set<Check> = []

        package var errors: Int { findings.count { $0.severity == .error } }
        package var warnings: Int { findings.count { $0.severity == .warning } }
        /// `3 problems, 12 warnings`, or that nothing was found.
        package var said: String {
            guard !findings.isEmpty else { return "No finding in \(checked) object\(checked == 1 ? "" : "s")" }
            let parts = [errors > 0 ? "\(errors) problem\(errors == 1 ? "" : "s")" : nil, warnings > 0 ? "\(warnings) warning\(warnings == 1 ? "" : "s")" : nil]
            return parts.compactMap { $0 }.joined(separator: ", ")
        }

        /// The findings of each check, the worst first.
        package var byCheck: [(check: Check, findings: [Finding])] {
            let grouped = Dictionary(grouping: findings, by: \.check)
            return grouped.keys.sorted { a, b in a.severity != b.severity ? a.severity > b.severity : a.code < b.code }.map { ($0, grouped[$0]!) }
        }
    }

    /// Every check over what was read: each object's own, a Service's pods
    /// and an Ingress's Services where those lists were read whole.
    package static func report(_ lists: Lists, now: Date = Date()) -> Report {
        var report = Report(checked: lists.objects, notes: lists.notes)
        var found: [Finding] = []
        // What owns a pod is checked first, top down: a container left to
        // its owner only when that owner was read and checked here — a
        // ReplicaSet to its Deployment, a Job to its CronJob, a pod to its
        // ReplicaSet, StatefulSet, DaemonSet or Job. One owned by what
        // wasn't read (a Rollout, an operator's, a list cut short) is checked itself.
        var checked: Set<Owner> = []
        let tiers: [[String]] = [
            ["deployments.apps", "statefulsets.apps", "daemonsets.apps", "cronjobs.batch"], ["replicasets.apps", "jobs.batch"], ["pods"],
        ]
        for tier in tiers {
            var next: Set<Owner> = []
            for name in tier {
                for item in lists.list(name)?.items ?? [] {
                    found += object(item, now: now) { checked.contains($0) }
                    next.insert(Owner.of(item))
                }
            }
            checked.formUnion(next)
        }
        let ordered = Set(tiers.joined())
        for read in reads where !ordered.contains(read.fullName) {
            for item in lists.list(read.fullName)?.items ?? [] { found += object(item, now: now) }
        }
        if let pods = lists.list("pods"), lists.whole("pods") {
            for service in lists.list("services")?.items ?? [] {
                if let finding = serviceSelection(service, pods: pods.items) { found.append(finding) }
            }
        } else if lists.list("pods") != nil, !(lists.list("services")?.items.isEmpty ?? true) {
            report.notes.append("Services' selections aren't checked: not every pod was read.")
        }
        if let jobs = lists.list("jobs.batch"), lists.whole("jobs.batch") {
            for cronJob in lists.list("cronjobs.batch")?.items ?? [] {
                if let finding = KubeCronJobRuns.finding(cronJob, runs: KubeCronJobRuns.runs(of: cronJob, jobs: jobs.items)) { found.append(finding) }
            }
        }
        if let services = lists.list("services"), lists.whole("services") {
            for ingress in lists.list("ingresses.networking.k8s.io")?.items ?? [] { found += ingressBackends(ingress, services: services) }
        }
        report.findings = Array(Set(found)).sorted(by: Finding.ordered)
        report.ran = ran(lists)
        return report
    }

    /// The lists a check reads: `whole`, each read whole; `optional`, each
    /// read whole or not served at all (none refused or cut short);
    /// `served`, at least one of the optional ones was read.
    private struct Needs {
        var whole: [String] = []
        var optional: [String] = []
        var served = false
    }

    private static func needs(_ check: Check) -> Needs {
        let workloads = ["deployments.apps", "statefulsets.apps", "daemonsets.apps", "cronjobs.batch", "replicasets.apps", "jobs.batch"]
        let gitOps = [
            "argoproj.io", "kustomize.toolkit.fluxcd.io", "helm.toolkit.fluxcd.io", "source.toolkit.fluxcd.io", "cert-manager.io",
        ]
        .flatMap { group in reads.filter { $0.group == group }.map(\.fullName) }
        switch check {
        case .noReadinessProbe, .noLivenessProbe, .noRequests, .noLimits, .latestImage:
            return Needs(whole: ["pods"], optional: workloads)
        case .serviceSelectsNone: return Needs(whole: ["pods", "services"])
        case .ingressMissingService, .ingressMissingPort: return Needs(whole: ["services", "ingresses.networking.k8s.io"])
        case .pdbNoDisruption: return Needs(whole: ["poddisruptionbudgets.policy"])
        case .hpaAtMax: return Needs(whole: ["horizontalpodautoscalers.autoscaling"])
        case .quotaExhausted: return Needs(whole: ["resourcequotas"])
        case .recentRestarts, .pendingLong: return Needs(whole: ["pods"])
        case .cronJobFailing: return Needs(whole: ["cronjobs.batch", "jobs.batch"])
        case .notReady: return Needs(optional: gitOps, served: true)
        case .argoDegraded, .argoOutOfSync: return Needs(whole: ["applications.argoproj.io"])
        }
    }

    /// The checks whose lists were all read whole.
    package static func ran(_ lists: Lists) -> Set<Check> {
        Set(
            Check.allCases.filter { check in
                let needs = needs(check)
                guard needs.whole.allSatisfy(lists.whole) else { return false }
                guard needs.optional.allSatisfy({ lists.whole($0) || lists.absent($0) }) else { return false }
                return !needs.served || needs.optional.contains(where: lists.whole)
            })
    }

    /// `ingressBackends` over a list.
    private static func ingressBackends(_ ingress: [String: Any], services: Lists.List) -> [Finding] {
        ingressBackends(ingress, services: services.items)
    }
}
