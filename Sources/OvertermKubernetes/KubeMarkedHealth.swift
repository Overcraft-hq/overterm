import Foundation

/// A marked object's kind, as the marks' reads know it (docs/design/
/// kubernetes/gitops.md, 14.4.1): the kinds with a health rule here, and
/// any other by its group and Kind. Pure.
package enum KubeMarkedKind: Hashable, Sendable, Comparable {
    case deployment, statefulSet, daemonSet, rollout, cronJob, job, service, ingress, persistentVolumeClaim, horizontalPodAutoscaler
    case other(group: String, kind: String)

    package init(group: String, kind: String) {
        switch (group, kind) {
        case ("apps", "Deployment"): self = .deployment
        case ("apps", "StatefulSet"): self = .statefulSet
        case ("apps", "DaemonSet"): self = .daemonSet
        case ("argoproj.io", "Rollout"): self = .rollout
        case ("batch", "CronJob"): self = .cronJob
        case ("batch", "Job"): self = .job
        case ("", "Service"): self = .service
        case ("networking.k8s.io", "Ingress"), ("extensions", "Ingress"): self = .ingress
        case ("", "PersistentVolumeClaim"): self = .persistentVolumeClaim
        case ("autoscaling", "HorizontalPodAutoscaler"): self = .horizontalPodAutoscaler
        default: self = .other(group: group, kind: kind)
        }
    }

    package init(_ kind: KubeResourceKind) { self.init(group: kind.group, kind: kind.kind) }

    package var group: String {
        switch self {
        case .deployment, .statefulSet, .daemonSet: "apps"
        case .rollout: "argoproj.io"
        case .cronJob, .job: "batch"
        case .service, .persistentVolumeClaim: ""
        case .ingress: "networking.k8s.io"
        case .horizontalPodAutoscaler: "autoscaling"
        case .other(let group, _): group
        }
    }

    package var kind: String {
        switch self {
        case .deployment: "Deployment"
        case .statefulSet: "StatefulSet"
        case .daemonSet: "DaemonSet"
        case .rollout: "Rollout"
        case .cronJob: "CronJob"
        case .job: "Job"
        case .service: "Service"
        case .ingress: "Ingress"
        case .persistentVolumeClaim: "PersistentVolumeClaim"
        case .horizontalPodAutoscaler: "HorizontalPodAutoscaler"
        case .other(_, let kind): kind
        }
    }

    /// As a row's tags count it: `2 Deploy · 1 Svc`.
    package var short: String {
        switch self {
        case .deployment: "Deploy"
        case .statefulSet: "STS"
        case .daemonSet: "DS"
        case .rollout: "Rollout"
        case .cronJob: "CronJob"
        case .job: "Job"
        case .service: "Svc"
        case .ingress: "Ing"
        case .persistentVolumeClaim: "PVC"
        case .horizontalPodAutoscaler: "HPA"
        case .other(_, let kind): kind
        }
    }

    /// What runs an app's code: without one read, an app's health can't
    /// be said from its Service alone (14.5).
    package var isWorkload: Bool {
        switch self {
        case .deployment, .statefulSet, .daemonSet, .rollout, .cronJob, .job: true
        default: false
        }
    }

    /// Whether its cells can hide what Argo CD's rule reads in its object
    /// — a paused Deployment, a stale generation, a stuck rollout whose old
    /// pods still serve — until a GET settles it (14.4.1): the workloads
    /// M1b settles. An HPA whose every target reads is Healthy from its row
    /// for good, a Job's row says what its conditions do: neither keeps
    /// its app "from rows".
    package var cellsMayHide: Bool {
        switch self {
        case .deployment, .statefulSet, .daemonSet, .rollout: true
        default: false
        }
    }

    private var order: Int {
        switch self {
        case .deployment: 0
        case .rollout: 1
        case .statefulSet: 2
        case .daemonSet: 3
        case .cronJob: 4
        case .job: 5
        case .service: 6
        case .ingress: 7
        case .persistentVolumeClaim: 8
        case .horizontalPodAutoscaler: 9
        case .other: 10
        }
    }

    package static func < (a: KubeMarkedKind, b: KubeMarkedKind) -> Bool {
        a.order != b.order ? a.order < b.order : (a.group, a.kind) < (b.group, b.kind)
    }
}

/// Argo CD's health of the objects marks name, by gitops-engine's built-in
/// rules as far as what is here can say (docs/design/kubernetes/gitops.md,
/// 14.5): from a row's cells (said "from its row" where cells can hide a
/// paused or stuck rollout), from the object (`KubeMarkedWorkloadWire`,
/// Argo CD's rule), and the app's verdict — the worst member, up to three
/// causes. Fixed English built from the facts; a condition's message only
/// in `detail`, for the hover and the brief. Pure.
package enum KubeMarkedHealth {
    /// Argo CD's health, in its order (`healthOrder`): best to worst.
    package enum Status: Int, CaseIterable, Comparable, Sendable {
        case healthy, suspended, progressing, missing, degraded, unknown

        package static func < (a: Status, b: Status) -> Bool { a.rawValue < b.rawValue }

        /// Argo CD's own word.
        package var word: String {
            switch self {
            case .healthy: "Healthy"
            case .suspended: "Suspended"
            case .progressing: "Progressing"
            case .missing: "Missing"
            case .degraded: "Degraded"
            case .unknown: "Unknown"
            }
        }

        /// The section's state for it. Never Drift, Blocked or Stuck:
        /// those need the Application.
        package var state: KubeGitOpsState {
            switch self {
            case .healthy: .ready
            case .suspended: .paused
            case .progressing: .progressing
            case .degraded: .failed
            case .missing, .unknown: .unknown
            }
        }

        /// Which cause is named first: Degraded, then Unknown, then the rest.
        fileprivate var causeOrder: Int {
            switch self {
            case .degraded: 0
            case .unknown: 1
            case .progressing: 2
            case .missing: 3
            case .suspended: 4
            case .healthy: 5
            }
        }
    }

    /// One object's health.
    package struct Verdict: Equatable, Hashable, Sendable {
        /// nil: no rule for its kind (it neither helps nor hurts), or not
        /// read yet (`unread`).
        package var status: Status?
        /// Fixed English: "2/4 updated", "rollout paused".
        package var sentence: String
        /// Settled from cells alone, which can hide a paused Deployment, a
        /// stale generation or a stuck rollout whose old pods still serve.
        package var fromRow = false
        /// Its rule needs the object, which hasn't been read (a CronJob, an
        /// HPA with an `<unknown>` target).
        package var unread = false
        /// Its state was scaled to zero (for the Rollout that runs instead).
        package var scaledToZero = false
        /// When its state began: a condition's `lastTransitionTime`, a
        /// CronJob's last scheduled run; else, while it isn't Healthy,
        /// when it was first read not ready here — a floor — or its row
        /// last changed. A date the Age column counts from as the page's
        /// clock moves, never a duration baked into `sentence`.
        package var since: Date?
        /// What `since` counts from, for the Age column's hover.
        package var sinceSaid: String?
        /// A condition's or a Rollout's message, scrubbed and cut: the
        /// hover's and the brief's only.
        package var detail: String?

        package init(
            status: Status? = nil, sentence: String, fromRow: Bool = false, unread: Bool = false, scaledToZero: Bool = false, since: Date? = nil, sinceSaid: String? = nil, detail: String? = nil
        ) {
            self.status = status
            self.sentence = sentence
            self.fromRow = fromRow
            self.unread = unread
            self.scaledToZero = scaledToZero
            self.since = since
            self.sinceSaid = sinceSaid
            self.detail = detail
        }
    }

    /// What a state's `since` counts from.
    package static let sinceCondition = "since its condition changed"
    package static let sinceScheduled = "since its last scheduled run"
    package static let sinceFirstRead = "since it was first read not ready here — it may be longer"
    package static let sinceRowChanged = "since its row was first read here or last changed"

    // MARK: From a row

    /// A row's health from its cells, where Argo CD's rule reads a field
    /// a cell shows. `notReadySince`: when the session first read the row
    /// not ready — the `since` of a state that isn't Healthy, so the Age
    /// column says how long ("0/3 ready" for 2h, a floor), as the page's
    /// clock moves.
    package static func row(_ kind: KubeMarkedKind, _ row: KubeRow, columns: [KubeColumn], marks: KubeMarkWire?, notReadySince: Date? = nil, now: Date) -> Verdict? {
        guard var verdict = cells(kind, row, columns: columns, marks: marks) else { return nil }
        if let status = verdict.status, status != .healthy, verdict.since == nil, let notReadySince {
            verdict.since = notReadySince
            verdict.sinceSaid = sinceFirstRead
        }
        return verdict
    }

    /// A workload whose cells say nothing of it: its object is to be read.
    /// Left out, its app would be one without a health check — Ready.
    private static let rowUnread = Verdict(status: nil, sentence: "its row doesn't say how it is", unread: true)

    private static func cells(_ kind: KubeMarkedKind, _ row: KubeRow, columns: [KubeColumn], marks: KubeMarkWire?) -> Verdict? {
        if marks?.deleting == true { return Verdict(status: .progressing, sentence: "pending deletion") }
        func cell(_ name: String) -> String? { row.cell(name, in: columns)?.text.trimmingCharacters(in: .whitespaces) }
        func number(_ name: String) -> Int? { cell(name).flatMap { Int($0) } }
        switch kind {
        case .rollout:
            // Its health is its phase (survey consequence 2), which no
            // printer column carries: equal counts can be Paused or an
            // aborted, Degraded canary. Only its object settles it.
            return Verdict(status: nil, sentence: "its phase isn't read yet", unread: true)
        case .deployment:
            // A Deployment's Ready is `ready/spec`.
            guard let ready = fraction(cell("Ready")) else { return rowUnread }
            let desired = ready.of
            let readyCount = ready.count
            let updated = number("Up-to-date") ?? desired
            let available = number("Available") ?? desired
            if desired == 0, readyCount == 0, available == 0 { return Verdict(status: .healthy, sentence: "scaled to 0", scaledToZero: true) }
            if updated < desired { return Verdict(status: .progressing, sentence: "\(updated)/\(desired) updated", fromRow: true) }
            if available < updated { return Verdict(status: .progressing, sentence: "\(available)/\(updated) available", fromRow: true, detail: podsHint) }
            if readyCount < desired { return Verdict(status: .progressing, sentence: "\(readyCount)/\(desired) ready", fromRow: true) }
            return Verdict(status: .healthy, sentence: "\(readyCount)/\(desired) ready", fromRow: true)
        case .statefulSet:
            guard let ready = fraction(cell("Ready")) else { return rowUnread }
            if ready.count < ready.of { return Verdict(status: .progressing, sentence: "\(ready.count)/\(ready.of) ready", fromRow: true) }
            return Verdict(status: .healthy, sentence: ready.of == 0 ? "scaled to 0" : "\(ready.count)/\(ready.of) ready", fromRow: true, scaledToZero: ready.of == 0)
        case .daemonSet:
            guard let desired = number("Desired") else { return rowUnread }
            let updated = number("Up-to-date") ?? desired
            let available = number("Available") ?? desired
            if updated < desired { return Verdict(status: .progressing, sentence: "\(updated)/\(desired) updated", fromRow: true) }
            if available < desired { return Verdict(status: .progressing, sentence: "\(available)/\(desired) available", fromRow: true) }
            return Verdict(status: .healthy, sentence: "\(available)/\(desired) available", fromRow: true)
        case .service:
            // kubectl prints `<pending>` for a LoadBalancer with no ingress yet.
            guard cell("Type") == "LoadBalancer" else { return Verdict(status: .healthy, sentence: "service") }
            let external = cell("External-IP") ?? ""
            if external.isEmpty || external == "<pending>" || external == "<none>" { return Verdict(status: .progressing, sentence: "load balancer not assigned") }
            return Verdict(status: .healthy, sentence: "load balancer assigned")
        case .ingress:
            let address = cell("Address") ?? ""
            return address.isEmpty
                ? Verdict(status: .progressing, sentence: "no address yet", detail: "as Argo CD shows it: many ingress controllers never fill the address")
                : Verdict(status: .healthy, sentence: "address assigned")
        case .persistentVolumeClaim:
            switch cell("Status") ?? "" {
            case "Bound": return Verdict(status: .healthy, sentence: "volume claim Bound")
            case "Pending": return Verdict(status: .progressing, sentence: "volume claim Pending")
            case "Lost": return Verdict(status: .degraded, sentence: "volume claim Lost")
            case let other: return Verdict(status: .unknown, sentence: other.isEmpty ? "volume claim's phase not said" : "volume claim \(KubeMarkWire.text(other, cap: 32) ?? "")")
            }
        case .horizontalPodAutoscaler:
            if (cell("Targets") ?? "").contains("<unknown>") { return Verdict(status: nil, sentence: "a target reads <unknown>", unread: true) }
            return Verdict(status: .healthy, sentence: "every target read", fromRow: true)
        case .cronJob:
            return Verdict(status: nil, sentence: "its last run isn't read yet", unread: true)
        case .job:
            switch cell("Status") ?? "" {
            case "Failed": return Verdict(status: .degraded, sentence: "job failed", fromRow: true)
            case "Complete", "Completed": return Verdict(status: .healthy, sentence: "job complete", fromRow: true)
            case "Suspended": return Verdict(status: .suspended, sentence: "job suspended", fromRow: true)
            default:
                if let done = fraction(cell("Completions")), done.count >= done.of {
                    return Verdict(status: .healthy, sentence: "job complete", fromRow: true)
                }
                return Verdict(status: .progressing, sentence: "job running", fromRow: true)
            }
        case .other:
            return nil
        }
    }

    // MARK: From the object

    /// An object's health by Argo CD's own rule; nil for a kind with none here.
    package static func object(_ wire: KubeMarkedWorkloadWire) -> Verdict? {
        let kind = KubeMarkedKind(group: wire.group, kind: wire.kind ?? "")
        if wire.metadata?.deletionTimestamp != nil { return Verdict(status: .progressing, sentence: "pending deletion") }
        let spec = wire.spec
        let status = wire.status
        let generation = wire.metadata?.generation ?? 0
        let observed = status?.observedGeneration ?? 0
        func said(_ since: Date?) -> String? { since == nil ? nil : sinceCondition }
        switch kind {
        case .deployment:
            if spec?.paused == true { return Verdict(status: .suspended, sentence: "rollout paused") }
            if generation > observed { return Verdict(status: .progressing, sentence: "waiting for the rollout to be observed") }
            if let stalled = wire.condition("Progressing"), stalled.reason == "ProgressDeadlineExceeded" {
                return Verdict(status: .degraded, sentence: "rollout stalled (ProgressDeadlineExceeded)", since: stalled.since, sinceSaid: said(stalled.since), detail: stalled.message)
            }
            let wanted = spec?.replicas ?? 1
            let updated = status?.updatedReplicas ?? 0
            let replicas = status?.replicas ?? 0
            let available = status?.availableReplicas ?? 0
            let since = wire.condition("Progressing")?.since
            if updated < wanted { return Verdict(status: .progressing, sentence: "\(updated)/\(wanted) updated", since: since, sinceSaid: said(since)) }
            if replicas > updated {
                let old = replicas - updated
                return Verdict(status: .progressing, sentence: "\(old) old \(old == 1 ? "replica" : "replicas") pending termination", since: since, sinceSaid: said(since))
            }
            if available < updated { return Verdict(status: .progressing, sentence: "\(available)/\(updated) available", since: since, sinceSaid: said(since), detail: podsHint) }
            return Verdict(status: .healthy, sentence: wanted == 0 ? "scaled to 0" : "\(available)/\(wanted) available", scaledToZero: wanted == 0)
        case .statefulSet:
            if observed == 0 || generation > observed { return Verdict(status: .progressing, sentence: "waiting for the update to be observed") }
            let wanted = spec?.replicas ?? 1
            let ready = status?.readyReplicas ?? 0
            if ready < wanted { return Verdict(status: .progressing, sentence: "\(ready)/\(wanted) ready") }
            let strategy = spec?.updateStrategy
            if strategy?.type == "RollingUpdate", let partition = strategy?.rollingUpdate?.partition {
                let updated = status?.updatedReplicas ?? 0
                if updated < wanted - partition { return Verdict(status: .progressing, sentence: "\(updated)/\(wanted - partition) updated (partitioned)") }
                return Verdict(status: .healthy, sentence: "partitioned roll out complete")
            }
            if strategy?.type == "OnDelete" { return Verdict(status: .healthy, sentence: "\(ready)/\(wanted) ready (OnDelete)") }
            if status?.updateRevision != status?.currentRevision { return Verdict(status: .progressing, sentence: "rolling update not complete") }
            return Verdict(status: .healthy, sentence: wanted == 0 ? "scaled to 0" : "\(ready)/\(wanted) ready", scaledToZero: wanted == 0)
        case .daemonSet:
            if generation > observed { return Verdict(status: .progressing, sentence: "waiting for the update to be observed") }
            if spec?.updateStrategy?.type == "OnDelete" { return Verdict(status: .healthy, sentence: "OnDelete") }
            let desired = status?.desiredNumberScheduled ?? 0
            let updated = status?.updatedNumberScheduled ?? 0
            let available = status?.numberAvailable ?? 0
            if updated < desired { return Verdict(status: .progressing, sentence: "\(updated)/\(desired) updated") }
            if available < desired { return Verdict(status: .progressing, sentence: "\(available)/\(desired) available") }
            return Verdict(status: .healthy, sentence: "\(available)/\(desired) available")
        case .rollout:
            // Argo CD's bundled Rollout check: the controller's own phase.
            if let observed = status?.observedGeneration, generation != 0, observed != generation {
                return Verdict(status: .progressing, sentence: "waiting for the rollout to be observed")
            }
            let detail = status?.message
            switch status?.phase {
            case "Healthy": return Verdict(status: .healthy, sentence: "rollout healthy", detail: detail)
            case "Paused": return Verdict(status: .suspended, sentence: "rollout paused", detail: detail)
            case "Degraded": return Verdict(status: .degraded, sentence: "rollout degraded", detail: detail)
            case "Progressing": return Verdict(status: .progressing, sentence: "rollout progressing", detail: detail)
            case nil: return Verdict(status: .progressing, sentence: "rollout not yet reported", detail: detail)
            case let other?: return Verdict(status: .unknown, sentence: "rollout phase \(other)", detail: detail)
            }
        case .cronJob:
            // Argo CD's bundled Lua (resource_customizations/batch/CronJob).
            if spec?.suspend == true { return Verdict(status: .healthy, sentence: "suspended") }
            guard let status else { return Verdict(status: .progressing, sentence: "not run yet") }
            if (status.active ?? 0) > 0 { return Verdict(status: .healthy, sentence: "a run is going") }
            guard let scheduled = status.lastScheduleTime.flatMap(date) else { return Verdict(status: .healthy, sentence: "not run yet") }
            guard let succeeded = status.lastSuccessfulTime.flatMap(date) else {
                return Verdict(status: .healthy, sentence: "never succeeded yet", detail: "Argo CD shows a CronJob that never succeeded Healthy: it may not be")
            }
            if succeeded < scheduled {
                let name = wire.metadata?.name.flatMap { KubeMarkWire.text($0, cap: 253) }
                return Verdict(status: .degraded, sentence: name.map { "last run of CronJob \($0) failed" } ?? "last run failed", since: scheduled, sinceSaid: sinceScheduled)
            }
            return Verdict(status: .healthy, sentence: "last run succeeded")
        case .horizontalPodAutoscaler:
            // Argo CD's v2 rule, from the conditions.
            let scale = wire.condition("AbleToScale")
            let active = wire.condition("ScalingActive")
            if let scale, ["FailedGetScale", "FailedUpdateScale"].contains(scale.reason ?? "") {
                return Verdict(status: .degraded, sentence: "can't scale (\(scale.reason ?? ""))", since: scale.since, sinceSaid: said(scale.since), detail: scale.message)
            }
            if let active, let reason = active.reason, failedMetric(reason) {
                return Verdict(status: .degraded, sentence: "metrics unavailable (\(reason))", since: active.since, sinceSaid: said(active.since), detail: active.message)
            }
            if scale?.status == "True" || wire.condition("ScalingLimited")?.status == "True" { return Verdict(status: .healthy, sentence: "scaling") }
            return Verdict(status: .progressing, sentence: "waiting to scale")
        case .job:
            if wire.condition("Failed")?.status == "True" {
                let failed = wire.condition("Failed")
                return Verdict(status: .degraded, sentence: "job failed", since: failed?.since, sinceSaid: said(failed?.since), detail: failed?.message)
            }
            if wire.condition("Suspended")?.status == "True" { return Verdict(status: .suspended, sentence: "job suspended") }
            if wire.condition("Complete")?.status == "True" { return Verdict(status: .healthy, sentence: "job complete") }
            return Verdict(status: .progressing, sentence: "job running")
        case .service, .ingress, .persistentVolumeClaim, .other:
            return nil
        }
    }

    // MARK: A detail's children, from their rows

    /// A pod's health by Argo CD's rule (gitops-engine's `getPodHealth`) as
    /// far as its row says it — a detail's only (14.2.3): shown, never
    /// counted toward its app's. A container waiting with a reason that
    /// starts `Err` or ends `Error` or `BackOff` (the Status cell says the
    /// reason) is Degraded; an init container's (`Init:…`) isn't — its pod
    /// is Pending, so Progressing; Succeeded is Healthy, Failed (Evicted,
    /// OOMKilled…) Degraded; Running is Healthy when every container is
    /// ready, else Degraded once one has restarted, else Progressing.
    package static func pod(_ row: KubeRow, columns: [KubeColumn]) -> Verdict {
        func cell(_ name: String) -> String { row.cell(name, in: columns)?.text.trimmingCharacters(in: .whitespaces) ?? "" }
        let status = KubeMarkWire.text(cell("Status"), cap: 64) ?? ""
        let ready = fraction(cell("Ready"))
        // "3 (2m ago)": the count first.
        let restarts = Int(cell("Restarts").split(separator: " ").first.map(String.init) ?? "") ?? 0
        let readySaid = ready.map { "\($0.count)/\($0.of) ready" } ?? "not ready"
        if status.hasPrefix("Init:") || ["Pending", "ContainerCreating", "PodInitializing"].contains(status) {
            return Verdict(status: .progressing, sentence: status.isEmpty ? "pending" : status, fromRow: true)
        }
        if status.hasPrefix("Err") || status.hasSuffix("Error") || status.hasSuffix("BackOff") {
            return Verdict(status: .degraded, sentence: status, fromRow: true)
        }
        switch status {
        case "Completed", "Succeeded":
            return Verdict(status: .healthy, sentence: "completed", fromRow: true)
        case "Running":
            if let ready, ready.of > 0, ready.count >= ready.of { return Verdict(status: .healthy, sentence: readySaid, fromRow: true) }
            if restarts > 0 {
                return Verdict(status: .degraded, sentence: "\(readySaid) after \(restarts) \(restarts == 1 ? "restart" : "restarts")", fromRow: true)
            }
            return Verdict(status: .progressing, sentence: readySaid, fromRow: true)
        case "Terminating":
            return Verdict(status: .progressing, sentence: "terminating", fromRow: true)
        case "Failed", "Evicted", "OOMKilled", "ContainerCannotRun", "DeadlineExceeded", "NodeLost", "Shutdown":
            return Verdict(status: .degraded, sentence: status, fromRow: true)
        default:
            return Verdict(status: .unknown, sentence: status.isEmpty ? "its state isn't said" : status, fromRow: true)
        }
    }

    /// A ReplicaSet's, from its Desired and Ready cells (Argo CD's rule
    /// reads its available replicas against its own): one scaled to 0 —
    /// an old one — is Healthy; fewer ready than desired, Progressing.
    package static func replicaSet(_ row: KubeRow, columns: [KubeColumn]) -> Verdict? {
        func number(_ name: String) -> Int? { row.cell(name, in: columns).flatMap { Int($0.text.trimmingCharacters(in: .whitespaces)) } }
        guard let desired = number("Desired") else { return rowUnread }
        let ready = number("Ready") ?? 0
        if desired == 0 { return Verdict(status: .healthy, sentence: "scaled to 0", fromRow: true, scaledToZero: true) }
        if ready < desired { return Verdict(status: .progressing, sentence: "\(ready)/\(desired) ready", fromRow: true) }
        return Verdict(status: .healthy, sentence: "\(ready)/\(desired) ready", fromRow: true)
    }

    /// The HPA reasons Argo CD's rule calls Degraded.
    private static func failedMetric(_ reason: String) -> Bool {
        ["FailedGetResourceMetric", "FailedGetObjectMetric", "FailedGetPodsMetric", "FailedGetExternalMetric", "FailedGetContainerResourceMetric"]
            .contains(reason) || reason == "FailedComputeMetricsReplicas" || reason == "InvalidSelector"
    }

    /// What a Progressing Deployment whose updated replicas aren't all
    /// available may hide: the list reads no pods.
    package static let podsHint = "not every updated replica is available: its pods may be failing, which the detail shows"

    private static func date(_ text: String) -> Date? { try? Date(text, strategy: .iso8601) }

    /// `3/4` as counts; nil for anything else.
    package static func fraction(_ text: String?) -> (count: Int, of: Int)? {
        guard let text else { return nil }
        let parts = text.split(separator: "/", omittingEmptySubsequences: false)
        guard parts.count == 2, let count = Int(parts[0].trimmingCharacters(in: .whitespaces)), let of = Int(parts[1].trimmingCharacters(in: .whitespaces))
        else { return nil }
        return (count, of)
    }

    // MARK: The app

    /// One member named as a cause.
    package struct Cause: Equatable, Sendable {
        package var member: KubeMarkedMember.ID
        package var status: Status
        package var sentence: String
        package var detail: String?

        /// "Deployment checkout-api".
        package var said: String { member.said }
    }

    /// An app's health.
    package struct AppVerdict: Equatable, Sendable {
        /// Argo CD's word for the app.
        package var status: Status
        /// Where it ranks: an Unknown app with a Degraded member sorts with
        /// Failed (decision D-7), one with none known worse stays Unknown —
        /// never hidden with the Ready ones.
        package var state: KubeGitOpsState
        /// What the row says: the state's word, or "Unknown" when Unknown
        /// ranks with a worse member.
        package var word: String
        /// The worst cause's sentence and its object, then how many more.
        package var why: String
        /// At most three, worst first (Argo CD names up to three).
        package var causes: [Cause] = []
        /// Causes past those three.
        package var more = 0
        /// Some member's state is from its row alone, or not read yet.
        package var fromRows = false
        /// When its state began: the worst cause's, or — Ready — Argo CD's
        /// last change, else the newest member's creation.
        package var since: Date?
        /// What `since` is, for the hover.
        package var sinceSaid: String?
        /// The hover's lines.
        package var notes: [String] = []
    }

    /// The sentence a Deployment its Rollout scales to 0 is said with.
    package static let scaledByRollout = "scaled by its Rollout"

    package static let noWorkload =
        "no Deployment, StatefulSet, DaemonSet, CronJob or Argo Rollout of it was read: its workload may be a kind not read here (a Job, a custom resource)"

    /// A member's health as its app counts it: a Deployment scaled to 0
    /// beside a Rollout (the one its `workloadRef` names, or any before a
    /// Rollout's object is read) said scaled by it.
    package static func member(_ member: KubeMarkedMember, in app: KubeMarkedApp) -> Verdict? {
        guard member.id.kind == .deployment, member.health?.scaledToZero == true, app.members.contains(where: { $0.id.kind == .rollout }) else {
            return member.health
        }
        let rolloutTargets = Set(app.members.compactMap(\.workloadRef))
        guard rolloutTargets.isEmpty || rolloutTargets.contains(member.id.name) else { return member.health }
        return Verdict(status: .healthy, sentence: scaledByRollout)
    }

    /// The app's health: the worst member by Argo CD's order, hooks and
    /// `ignore-healthcheck` members skipped, kinds with no rule left out;
    /// a Deployment scaled to 0 beside a Rollout said scaled by it. An app
    /// with members that have a rule but no workload read is Unknown, not
    /// Ready from its Service; one none of whose members has a rule is
    /// Ready, as Argo CD says. "From rows" while a member waits for its
    /// object or a workload is said from its cells alone — the members
    /// named —, never for an HPA or a Job its row settles for good; its
    /// state's `since` is its worst cause's, and what that counts from.
    package static func app(_ app: KubeMarkedApp) -> AppVerdict {
        var counted: [(member: KubeMarkedMember, verdict: Verdict?)] = []
        var byRollout = Set<KubeMarkedMember.ID>()
        for member in app.members where !member.marks.ignoreHealthcheck {
            let verdict = Self.member(member, in: app)
            if verdict?.sentence == scaledByRollout { byRollout.insert(member.id) }
            counted.append((member, verdict))
        }
        var notes: [String] = []
        let ignored = app.members.count - counted.count
        if ignored > 0 { notes.append("\(ignored) with ignore-healthcheck: not counted, as in Argo CD") }
        if !app.hooks.isEmpty { notes.append("\(app.hooks.count) \(app.hooks.count == 1 ? "hook" : "hooks"): not counted, as in Argo CD") }
        let rated = counted.filter { $0.verdict?.status != nil }
        let unread = counted.filter { $0.verdict?.unread == true }
        for (member, _) in unread {
            notes.append(member.id.kind == .horizontalPodAutoscaler ? "an HPA's state wasn't read: \(member.said)" : "not read yet: \(member.said)")
        }
        // Only a workload's cells can hide what its object says, and only a
        // workload's object settles it: an HPA Healthy from its row, a Job's
        // row, never keep the app "from rows".
        let fromRow = rated.filter { $0.verdict?.fromRow == true && $0.member.id.kind.cellsMayHide }.map(\.member)
        let fromRows = !unread.isEmpty || !fromRow.isEmpty
        if !fromRow.isEmpty { notes.append(fromRowNote(fromRow)) }
        if counted.isEmpty || (rated.isEmpty && unread.isEmpty) {
            notes.append("no member here has a health check; Argo CD shows such an app Healthy")
            return ready(app, count: 0, fromRows: false, notes: notes)
        }
        // A workload counts as read only with a health of its own: never a
        // CronJob or Rollout not yet read, nor the Deployment said scaled by
        // its Rollout (its 0 says nothing of the app).
        let workloadRead = rated.contains { entry in
            entry.member.id.kind.isWorkload && !byRollout.contains(entry.member.id)
        }
        if !workloadRead {
            let waiting = unread.contains { $0.member.id.kind.isWorkload }
            return AppVerdict(status: .unknown, state: .unknown, word: "Unknown", why: waiting ? "not read yet" : noWorkload, fromRows: fromRows || waiting, notes: notes)
        }
        guard let worst = rated.compactMap(\.verdict?.status).max() else {
            return AppVerdict(status: .unknown, state: .unknown, word: "Unknown", why: "not read yet", fromRows: true, notes: notes)
        }
        if worst == .healthy { return ready(app, count: rated.count, fromRows: fromRows, notes: notes) }
        var causes = rated.compactMap { entry -> Cause? in
            guard let verdict = entry.verdict, let status = verdict.status, status != .healthy else { return nil }
            return Cause(member: entry.member.id, status: status, sentence: verdict.sentence, detail: verdict.detail)
        }
        causes.sort { ($0.status.causeOrder, $0.member) < ($1.status.causeOrder, $1.member) }
        let known = rated.compactMap(\.verdict?.status).filter { $0 != .unknown && $0 != .missing }.max()
        let state: KubeGitOpsState
        if worst == .unknown {
            state = known.map { $0 > .healthy ? $0.state : .unknown } ?? .unknown
        } else {
            state = worst.state
        }
        let first = causes[0]
        var why = "\(first.sentence) · \(first.said)"
        if causes.count > 1 { why += " · and \(causes.count - 1) more" }
        let worstVerdict = rated.first { $0.member.id == first.member }?.verdict
        let since = worstVerdict?.since
        notes.insert("Argo CD's rule: \(worst.word)", at: 0)
        return AppVerdict(
            status: worst, state: state, word: worst == .unknown ? "Unknown" : state.word, why: why, causes: Array(causes.prefix(3)),
            more: max(0, causes.count - 3), fromRows: fromRows, since: since, sinceSaid: since == nil ? nil : worstVerdict?.sinceSaid ?? sinceCondition, notes: notes)
    }

    /// The members said from their rows alone, named — the first three,
    /// then how many more — and what their cells can hide.
    package static func fromRowNote(_ members: [KubeMarkedMember]) -> String {
        let named = members.prefix(3).map(\.said)
        let more = members.count - named.count
        let who = KubeMarkedReading.joined(named + (more > 0 ? ["\(more) more"] : []))
        let whose = members.count == 1 ? "is from its row" : "are from their rows"
        return "\(who) \(whose): cells alone can hide a paused Deployment or a stuck rollout whose old pods still serve"
    }

    private static func ready(_ app: KubeMarkedApp, count: Int, fromRows: Bool, notes: [String]) -> AppVerdict {
        var notes = notes
        notes.insert("Argo CD's rule: Healthy", at: 0)
        let since: Date?
        let sinceSaid: String?
        if let changed = app.argoChanged {
            since = changed
            sinceSaid = "last change applied by Argo CD"
        } else {
            since = app.members.compactMap(\.created).max()
            sinceSaid = since == nil ? nil : "its newest object's age"
            notes.append("Argo CD's last change isn't readable here")
        }
        let why = count == 0 ? "no member with a health check" : "\(count) \(count == 1 ? "object" : "objects") ready"
        return AppVerdict(status: .healthy, state: .ready, word: KubeGitOpsState.ready.word, why: why, fromRows: fromRows, since: since, sinceSaid: sinceSaid, notes: notes)
    }
}
