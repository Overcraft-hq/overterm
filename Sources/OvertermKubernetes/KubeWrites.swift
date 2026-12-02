import Foundation
import NIOHTTP1

/// A write refused before it left Overterm: the context is read-only (its
/// `writable` setting is false, whatever its class), or the
/// connection reads only.
package struct KubeWriteRefused: Error, Equatable, LocalizedError, CustomStringConvertible {
    package var reason: String
    package var errorDescription: String? { reason }
    package var description: String { reason }
}

/// What the page can change in a cluster (stage 2a, part 1 —
/// docs/design/kubernetes/analysis.md, Sections 2.4, 2.9 and 5). Each goes
/// through one guard path (`KubernetesPageModel+Writes`): the class check
/// (`KubeWriteCheck`), the access review, the confirmation naming the
/// context and namespace, the typed name where rule 4 says, then the
/// request (`KubeWrites`) and its outcome said (`KubeWriteOutcome`).
package enum KubeWriteVerb: String, CaseIterable, Sendable {
    /// It deletes (D-1): its sheet leaves Return on Cancel. A restart,
    /// a scale or a cordon doesn't — what they change can be set back.
    package var destroys: Bool { [.delete, .recreate, .forceDelete, .removeFinalizers, .evict].contains(self) }

    /// `DELETE`, in the background, after the pod's grace period.
    case delete
    /// A pod deleted so its controller makes it again (`r` on a pod).
    case recreate
    /// A pod deleted with no grace period: the kubelet isn't waited for.
    case forceDelete
    /// The object's finalizers taken away: a JSON patch.
    case removeFinalizers
    /// A pod evicted through its `eviction` subresource, as drain does: PDBs respected.
    case evict
    /// A rollout restarted: kubectl's `restartedAt` annotation on the template.
    case restart
    /// The `scale` subresource's replicas.
    case scale
    /// A pod's containers' cpu and memory changed in place: its `resize`
    /// subresource (stage 3b, `KubeResize`).
    case resize
    /// A Deployment's rollout paused: `spec.paused` (kubectl rollout pause).
    case pause
    /// …and resumed.
    case resume
    /// A CronJob run now: a Job made from its `jobTemplate`, as `kubectl
    /// create job --from=cronjob/…` makes it.
    case trigger
    /// A CronJob's schedule suspended: `spec.suspend`.
    case suspend
    /// …and resumed.
    case unsuspend
    /// A node marked unschedulable: `spec.unschedulable` (kubectl cordon).
    case cordon
    /// …and schedulable again.
    case uncordon
    /// A namespace made: the page's, not a row's (`N`, its sheet).
    case createNamespace
    /// Flux asked to reconcile now: `reconcile.fluxcd.io/requestedAt` (stage 4, `KubeGitOps`).
    case reconcile
    /// Flux's reconciliation suspended: `spec.suspend`, as `flux suspend` sets it.
    case fluxSuspend
    /// …and resumed, a reconcile asked at once, as `flux resume` does.
    case fluxResume
    /// An Argo CD Application compared with its source again: `argocd.argoproj.io/refresh`.
    case refresh
    /// …its manifests rendered again too, the repo server's cache skipped: `refresh: hard`.
    case hardRefresh
    /// An Argo CD Application's running operation ended: its phase set to `Terminating`.
    case terminateOperation
    /// An Argo CD Application's auto-sync off: `spec.syncPolicy.automated` taken away.
    case autoSyncOff
    /// …and on again.
    case autoSyncOn
    /// A Flux HelmRelease installed or upgraded once at its next reconcile, whatever its remediation: `--force`.
    case fluxForce

    package var title: String {
        switch self {
        case .delete: "Delete…"
        case .recreate: "Delete to Recreate…"
        case .forceDelete: "Force Delete…"
        case .removeFinalizers: "Remove Finalizers…"
        case .evict: "Evict…"
        case .restart: "Rollout Restart…"
        case .scale: "Scale…"
        case .resize: "Resize in Place…"
        case .pause: "Pause Rollout…"
        case .resume: "Resume Rollout…"
        case .trigger: "Trigger Now…"
        case .suspend: "Suspend…"
        case .unsuspend: "Resume Schedule…"
        case .cordon: "Cordon…"
        case .uncordon: "Uncordon…"
        case .createNamespace: "New Namespace…"
        case .reconcile: "Reconcile…"
        case .fluxSuspend: "Suspend Reconciliation…"
        case .fluxResume: "Resume Reconciliation…"
        case .refresh: "Refresh…"
        case .hardRefresh: "Hard Refresh…"
        case .terminateOperation: "Terminate Operation…"
        case .autoSyncOff: "Turn Off Auto-Sync…"
        case .autoSyncOn: "Turn On Auto-Sync…"
        case .fluxForce: "Force Upgrade…"
        }
    }

    package var label: String {
        switch self {
        case .delete: "Delete"
        case .recreate: "Recreate"
        case .forceDelete: "Force Delete"
        case .removeFinalizers: "Finalizers"
        case .evict: "Evict"
        case .restart: "Restart"
        case .scale: "Scale"
        case .resize: "Resize"
        case .pause: "Pause"
        case .resume, .unsuspend: "Resume"
        case .trigger: "Trigger"
        case .suspend: "Suspend"
        case .cordon: "Cordon"
        case .uncordon: "Uncordon"
        case .createNamespace: "Create"
        case .reconcile: "Reconcile"
        case .fluxSuspend: "Suspend"
        case .fluxResume: "Resume"
        case .refresh: "Refresh"
        case .hardRefresh: "Hard Refresh"
        case .terminateOperation: "Terminate"
        case .autoSyncOff: "Auto-Sync Off"
        case .autoSyncOn: "Auto-Sync On"
        case .fluxForce: "Force"
        }
    }

    package var symbol: String {
        switch self {
        case .delete, .forceDelete: "trash"
        case .recreate, .restart: "arrow.clockwise"
        case .removeFinalizers: "scissors"
        case .evict: "arrow.up.forward.square"
        case .scale: "plusminus"
        case .resize: "arrow.up.left.and.arrow.down.right"
        case .pause, .suspend: "pause.circle"
        case .resume, .unsuspend: "play.circle"
        case .trigger: "play.fill"
        case .cordon: "nosign"
        case .uncordon: "checkmark.circle"
        case .createNamespace: "plus.square.dashed"
        case .reconcile, .refresh: "arrow.triangle.2.circlepath"
        case .fluxSuspend: "pause.circle"
        case .fluxResume: "play.circle"
        case .hardRefresh: "arrow.triangle.2.circlepath.circle"
        case .terminateOperation: "stop.circle"
        case .autoSyncOff: "pause.circle"
        case .autoSyncOn: "play.circle"
        case .fluxForce: "bolt.circle"
        }
    }

    /// What a verb that sets a state sets (`KubeWriteToggle`): pause,
    /// suspend, cordon true; their opposites false.
    package var toggle: (KubeWriteToggle, Bool)? {
        switch self {
        case .pause: (.paused, true)
        case .resume: (.paused, false)
        case .suspend: (.suspended, true)
        case .unsuspend: (.suspended, false)
        case .fluxSuspend: (.suspended, true)
        case .fluxResume: (.suspended, false)
        case .cordon: (.unschedulable, true)
        case .uncordon: (.unschedulable, false)
        default: nil
        }
    }

    /// Pause's resume, cordon's uncordon: the same state the other way.
    package var opposite: KubeWriteVerb? {
        switch self {
        case .pause: .resume
        case .resume: .pause
        case .suspend: .unsuspend
        case .unsuspend: .suspend
        case .fluxSuspend: .fluxResume
        case .fluxResume: .fluxSuspend
        case .cordon: .uncordon
        case .uncordon: .cordon
        default: nil
        }
    }
}

/// A state a verb turns on or off, each a field of the object's spec: a
/// Deployment's rollout paused, a CronJob suspended, a node unschedulable.
/// Read from the object whole (never a Secret: these kinds have no
/// values to hide), or from a row's cells where the server's Table says
/// it (a CronJob's Suspend, a node's Status). Pure.
package enum KubeWriteToggle: String, Sendable {
    case paused, suspended, unschedulable

    package var field: String {
        switch self {
        case .paused: "paused"
        case .suspended: "suspend"
        case .unschedulable: "unschedulable"
        }
    }

    /// The object's spec says it.
    package func state(of object: [String: Any]) -> Bool {
        ((object["spec"] as? [String: Any])?[field] as? Bool) == true
    }

    /// What a row's cells say, where the server's columns say it; nil where
    /// they don't (a Deployment's rows don't say it's paused).
    package func state(cells: [String: String]) -> Bool? {
        switch self {
        case .paused: nil
        case .suspended: cells["Suspend"].flatMap { ["true": true, "false": false][$0.lowercased()] }
        case .unschedulable: cells["Status"].map { $0.split(separator: ",").contains("SchedulingDisabled") }
        }
    }

    /// `deployment shop/web is paused already.`
    package func already(_ on: Bool, _ object: String) -> String {
        switch (self, on) {
        case (.paused, true): "\(object)'s rollout is paused already."
        case (.paused, false): "\(object)'s rollout isn't paused."
        case (.suspended, true): "\(object) is suspended already."
        case (.suspended, false): "\(object) isn't suspended."
        case (.unschedulable, true): "\(object) is cordoned already."
        case (.unschedulable, false): "\(object) isn't cordoned."
        }
    }
}

/// Whether a write may be done on a context, and what it asks first. Pure.
package struct KubeWriteRule: Equatable, Sendable {
    /// Why it may not be done here; nil when it may.
    package var refused: String?
    /// What the access review (SelfSubjectAccessReview) is asked first.
    package var access: KubeAccess?
    /// The object's name typed to confirm (rule 4).
    package var typedName = false
    /// What the confirmation warns of.
    package var warning: String?

    package var allowed: Bool { refused == nil }
}

/// The class check for writes (rules 1, 2 and 4): every write verb against
/// the context's class and writability, and the kind's verbs as discovery
/// says them. Nothing it refuses is sent. Pure.
package enum KubeWriteCheck {
    /// Whether `kind` has the verb at all — offered in its menu.
    package static func offered(_ verb: KubeWriteVerb, on kind: KubeResourceKind) -> Bool {
        let pods = kind.group.isEmpty && kind.resource == "pods"
        switch verb {
        case .delete: return kind.verbs.contains("delete")
        case .recreate, .forceDelete: return pods && kind.verbs.contains("delete")
        case .removeFinalizers: return kind.verbs.contains("patch")
        case .evict: return pods && kind.subresources.contains("eviction")
        case .restart: return kind.group == "apps" && ["deployments", "statefulsets", "daemonsets"].contains(kind.resource) && kind.verbs.contains("patch")
        case .scale: return kind.subresources.contains("scale")
        // Offered on every server's pods, refused with why where it isn't served.
        case .resize: return pods && kind.verbs.contains("patch")
        // kubectl rollout pause takes Deployments only.
        case .pause, .resume: return kind.group == "apps" && kind.resource == "deployments" && kind.verbs.contains("patch")
        // The CronJob is read whole for its jobTemplate.
        case .trigger: return isCronJob(kind) && kind.verbs.contains("get")
        case .suspend, .unsuspend: return isCronJob(kind) && kind.verbs.contains("patch")
        case .cordon, .uncordon: return kind.group.isEmpty && kind.resource == "nodes" && kind.verbs.contains("patch")
        case .createNamespace: return isNamespace(kind) && kind.verbs.contains("create")
        case .reconcile, .fluxSuspend, .fluxResume: return KubeGitOps.flux(kind) != nil && kind.verbs.contains("patch")
        case .refresh, .hardRefresh, .terminateOperation, .autoSyncOff, .autoSyncOn: return KubeGitOps.isArgoApplication(kind) && kind.verbs.contains("patch")
        case .fluxForce: return kind.fullName == "helmreleases.helm.toolkit.fluxcd.io" && kind.verbs.contains("patch")
        }
    }

    package static func isCronJob(_ kind: KubeResourceKind) -> Bool { kind.group == "batch" && kind.resource == "cronjobs" }
    package static func isNamespace(_ kind: KubeResourceKind) -> Bool { kind.group.isEmpty && kind.resource == "namespaces" }

    /// What the access review is asked: `delete pods`, `patch deployments.apps/scale`, `create pods/eviction`.
    package static func access(_ verb: KubeWriteVerb, on kind: KubeResourceKind) -> KubeAccess {
        switch verb {
        case .delete, .recreate, .forceDelete: KubeAccess(verb: "delete", resource: kind.fullName)
        case .removeFinalizers, .restart, .pause, .resume, .suspend, .unsuspend, .cordon, .uncordon, .reconcile, .fluxSuspend, .fluxResume, .refresh,
            .hardRefresh, .terminateOperation, .autoSyncOff, .autoSyncOn, .fluxForce:
            KubeAccess(verb: "patch", resource: kind.fullName)
        case .evict: KubeAccess(verb: "create", resource: "pods/eviction")
        case .scale: KubeAccess(verb: "patch", resource: kind.fullName + "/scale")
        case .resize: KubeAccess(verb: "patch", resource: "pods/resize")
        // What is made is a Job, in the CronJob's namespace.
        case .trigger: KubeAccess(verb: "create", resource: "jobs.batch")
        case .createNamespace: KubeAccess(verb: "create", resource: "namespaces")
        }
    }

    /// `replicas`: what a scale would set, for scaling to 0. `gitOps`:
    /// what a GitOps object's delete takes with it, as read after the
    /// review; `held`: what a namespace's GitOps objects take with it;
    /// `resume`: what a Flux object's resume on production applies.
    package static func rule(
        _ verb: KubeWriteVerb, for context: KubeContext, kind: KubeResourceKind, replicas: Int? = nil, gitOps: KubeGitOpsDelete? = nil,
        held: KubeNamespaceGitOps? = nil, resume: KubeFluxResume? = nil, autoSync: KubeGitOps.ArgoAutoSync? = nil
    ) -> KubeWriteRule {
        guard offered(verb, on: kind) else {
            return KubeWriteRule(refused: "A \(kind.kind.isEmpty ? kind.resource : kind.kind) has no \(verb.label.lowercased()).")
        }
        if verb == .resize, !KubeResize.supported(kind) { return KubeWriteRule(refused: KubeResize.unsupported) }
        guard context.isWritable else { return KubeWriteRule(refused: readOnly(context)) }
        let production = context.isProduction
        let namespace = kind.group.isEmpty && kind.resource == "namespaces"
        let typed: Bool =
            switch verb {
            // Section 2.4: always with the name typed.
            case .forceDelete, .removeFinalizers: true
            // An Application, a Kustomization, a HelmRelease: their controller deletes what they manage (gitops.md, decision 13).
            case .delete: production || namespace || KubeGitOpsDelete.cascades(kind)
            case .recreate: production
            case .scale: production && replicas == 0
            // Not in rule 4's list: each is undone by its opposite (a
            // triggered Job by deleting it), and asked all the same.
            case .evict, .restart, .resize, .pause, .resume, .trigger, .suspend, .unsuspend, .cordon, .uncordon, .createNamespace: false
            // GitOps' own verbs: each asks its controller for what it does anyway, or is undone by its opposite.
            case .reconcile, .fluxSuspend, .refresh, .hardRefresh, .autoSyncOff: false
            // An operation stopped part way leaves what it applied so far; auto-sync on syncs from git at
            // once, as a sync does; a forced upgrade reinstalls whatever its remediation said: as an upgrade does.
            case .terminateOperation, .autoSyncOn, .fluxForce: production
            // …but a resume on production applies whatever git holds now, pruning with it (gitops.md, G0d).
            case .fluxResume: production && resume?.prune == true
            }
        return KubeWriteRule(
            access: access(verb, on: kind), typedName: typed, warning: warning(verb, kind: kind, gitOps: gitOps, held: held, resume: production ? resume : nil, autoSync: autoSync))
    }

    /// A GitOps object's delete always warns: of what was read, else of the
    /// worst case — never nothing.
    package static func warning(
        _ verb: KubeWriteVerb, kind: KubeResourceKind, gitOps: KubeGitOpsDelete? = nil, held: KubeNamespaceGitOps? = nil, resume: KubeFluxResume? = nil,
        autoSync: KubeGitOps.ArgoAutoSync? = nil
    ) -> String? {
        switch verb {
        case .fluxResume where resume != nil: return resume?.said
        case .delete where isNamespace(kind):
            return (["Everything in the namespace is deleted with it."] + [held?.said].compactMap { $0 }).joined(separator: " ")
        case .delete where KubeGitOpsDelete.tool(kind) != nil:
            let tool = KubeGitOpsDelete.tool(kind)!
            return (gitOps?.tool == tool ? gitOps! : .unread(tool, "")).said
        default: break
        }
        return switch verb {
        case .forceDelete:
            "Force deleting doesn't wait for the kubelet to say the pod stopped: its containers may still be running on their node, "
                + "and a StatefulSet's pod may run twice."
        case .removeFinalizers:
            "A finalizer is a controller's promise to clean up — a volume, a load balancer, DNS — before the object goes. "
                + "Removed, that cleanup may never happen, and an object already being deleted goes at once."
        case .fluxSuspend:
            "While it is suspended Flux applies nothing from its source, and puts back nothing changed by hand."
        case .hardRefresh:
            "A hard refresh makes Argo CD's repo server render its manifests again, its cache skipped: slow and costly on a large app or a busy repo server."
        case .terminateOperation:
            "What the operation applied so far stays: the app is left part synced until the next sync, and a hook it started may still be running."
        case .autoSyncOff:
            "Argo CD no longer deploys what is pushed to git, nor puts back what is changed by hand, until auto-sync is on again."
                + (autoSync?.settings.map { " Its \($0) settings go with it: turned on again here, auto-sync has neither." } ?? "")
                + " If the Application itself comes from git (an app of apps), its parent may put auto-sync back."
        case .autoSyncOn:
            "Argo CD syncs it from git at once if it is out of sync, then whenever git changes."
                + (autoSync?.present == true && autoSync?.settings != nil
                    ? " Its \(autoSync?.settings ?? "") settings are kept."
                    : " Prune and self-heal stay off: argocd app set --auto-prune / --self-heal turn them on.")
        case .fluxForce:
            "Its next reconcile installs or upgrades the release whatever its remediation says — a failed release is tried again — then it reconciles as before."
        case .resize:
            "A pod its controller made gets its template's values back when it is made again: change the template to keep them. "
                + "The kubelet may not apply it at once (the pod's PodResizePending condition says why)."
        default: nil
        }
    }

    /// Why a context takes no write.
    package static func readOnly(_ context: KubeContext) -> String {
        "This context is read-only: Overterm changes nothing here (its writable setting)."
    }
}

/// One write as it goes to the API server. Pure.
package struct KubeWriteRequest: Equatable, Sendable {
    package var method: HTTPMethod
    /// With its query.
    package var path: String
    package var body: Data
    package var contentType: String

    /// The body read back, for the tests.
    package var json: Any? { try? JSONSerialization.jsonObject(with: body) }
}

/// The requests each verb is, as kubectl makes them (docs/design/kubernetes/
/// analysis.md, Section 4, Writes). Pure.
package enum KubeWrites {
    /// managedFields says who changed it.
    package static let fieldManager = "overterm"
    package static let restartedAt = "kubectl.kubernetes.io/restartedAt"
    package static let mergePatch = "application/merge-patch+json"
    package static let strategicPatch = "application/strategic-merge-patch+json"
    package static let jsonPatch = "application/json-patch+json"

    /// `DELETE` with DeleteOptions: in the background (what it owns goes
    /// after it), `gracePeriodSeconds` only when given — 0 forces it.
    package static func delete(_ ref: KubeObjectRef, gracePeriod: Int? = nil) -> KubeWriteRequest {
        var options: [String: Any] = ["apiVersion": "v1", "kind": "DeleteOptions", "propagationPolicy": "Background"]
        if let gracePeriod { options["gracePeriodSeconds"] = gracePeriod }
        return KubeWriteRequest(method: .DELETE, path: path(ref), body: encode(options), contentType: "application/json")
    }

    /// A JSON patch: the finalizers confirmed are tested first, so one
    /// added meanwhile fails the patch (422) instead of going unseen.
    package static func removeFinalizers(_ ref: KubeObjectRef, finalizers: [String]) -> KubeWriteRequest {
        let patch: [[String: Any]] = [
            ["op": "test", "path": "/metadata/finalizers", "value": finalizers], ["op": "remove", "path": "/metadata/finalizers"],
        ]
        return KubeWriteRequest(method: .PATCH, path: managed(path(ref)), body: encode(patch), contentType: jsonPatch)
    }

    /// `POST pods/{p}/eviction`: the API refuses with a 429 when a
    /// PodDisruptionBudget doesn't allow it now.
    package static func evict(_ ref: KubeObjectRef) -> KubeWriteRequest {
        var metadata = ["name": ref.name]
        if let namespace = ref.namespace { metadata["namespace"] = namespace }
        let eviction: [String: Any] = ["apiVersion": "policy/v1", "kind": "Eviction", "metadata": metadata]
        return KubeWriteRequest(method: .POST, path: path(ref) + "/eviction", body: encode(eviction), contentType: "application/json")
    }

    /// kubectl rollout restart's patch: the template's `restartedAt`
    /// annotation set to now, so the controller rolls every pod.
    package static func restart(_ ref: KubeObjectRef, at date: Date) -> KubeWriteRequest {
        let patch: [String: Any] = ["spec": ["template": ["metadata": ["annotations": [restartedAt: stamp(date)]]]]]
        return KubeWriteRequest(method: .PATCH, path: managed(path(ref)), body: encode(patch), contentType: strategicPatch)
    }

    /// The `scale` subresource's replicas, as a merge patch (RBAC: `patch` on `<kind>/scale`).
    package static func scale(_ ref: KubeObjectRef, replicas: Int) -> KubeWriteRequest {
        KubeWriteRequest(
            method: .PATCH, path: managed(path(ref) + "/scale"), body: encode(["spec": ["replicas": replicas]]), contentType: mergePatch)
    }

    /// A state's field set, as kubectl sets it: rollout pause and cordon
    /// as a strategic merge patch, their opposites with the field taken
    /// away (`null`: false is its default and kubectl's patch omits it); a
    /// CronJob's `suspend` as a merge patch, false said, as `kubectl patch`
    /// would be typed.
    package static func toggle(_ ref: KubeObjectRef, _ toggle: KubeWriteToggle, on: Bool) -> KubeWriteRequest {
        switch toggle {
        case .suspended:
            return KubeWriteRequest(method: .PATCH, path: managed(path(ref)), body: encode(["spec": ["suspend": on]]), contentType: mergePatch)
        case .paused, .unschedulable:
            let value: Any = on ? true : NSNull()
            return KubeWriteRequest(method: .PATCH, path: managed(path(ref)), body: encode(["spec": [toggle.field: value]]), contentType: strategicPatch)
        }
    }

    package static let instantiate = "cronjob.kubernetes.io/instantiate"

    /// A manual run's name: the CronJob's, `-manual-` and five characters,
    /// within a Job's 63 (a CronJob's own may be 52).
    package static func manualJobName(_ cronJob: String, suffix: String) -> String {
        let tail = "-manual-" + suffix
        var head = String(cronJob.prefix(63 - tail.count))
        while head.hasSuffix("-") || head.hasSuffix(".") { head.removeLast() }
        return head + tail
    }

    /// Five characters a Job name may hold.
    package static func randomSuffix() -> String { String((0..<5).map { _ in "bcdfghjklmnpqrstvwxz2456789".randomElement()! }) }

    /// `kubectl create job <name> --from=cronjob/<c>`, as kubectl makes the
    /// Job: the CronJob's `jobTemplate` spec, its labels, its annotations
    /// over `cronjob.kubernetes.io/instantiate: manual`, and the CronJob as
    /// its controller (so it is listed among the CronJob's jobs), blocking
    /// its owner's foreground deletion as `metav1.NewControllerRef` does. Nil when
    /// the object isn't a CronJob with a jobTemplate.
    package static func trigger(_ ref: KubeObjectRef, cronJob object: [String: Any], job name: String) -> KubeWriteRequest? {
        guard let metadata = object["metadata"] as? [String: Any], let uid = metadata["uid"] as? String,
            let template = (object["spec"] as? [String: Any])?["jobTemplate"] as? [String: Any], let spec = template["spec"] as? [String: Any]
        else { return nil }
        let own = template["metadata"] as? [String: Any] ?? [:]
        var annotations: [String: Any] = [instantiate: "manual"]
        for (key, value) in own["annotations"] as? [String: Any] ?? [:] { annotations[key] = value }
        var jobMetadata: [String: Any] = [
            "name": name, "annotations": annotations,
            "ownerReferences": [["apiVersion": "batch/v1", "kind": "CronJob", "name": ref.name, "uid": uid, "controller": true, "blockOwnerDeletion": true]],
        ]
        if let namespace = ref.namespace { jobMetadata["namespace"] = namespace }
        if let labels = own["labels"] as? [String: Any], !labels.isEmpty { jobMetadata["labels"] = labels }
        let job: [String: Any] = ["apiVersion": "batch/v1", "kind": "Job", "metadata": jobMetadata, "spec": spec]
        let jobs = "/apis/batch/v1" + (ref.namespace.map { "/namespaces/\(KubePath.segment($0))" } ?? "") + "/jobs"
        return KubeWriteRequest(method: .POST, path: managed(jobs), body: encode(job), contentType: "application/json")
    }

    /// A namespace made, nothing but its name.
    package static func createNamespace(_ ref: KubeObjectRef) -> KubeWriteRequest {
        let namespace: [String: Any] = ["apiVersion": "v1", "kind": "Namespace", "metadata": ["name": ref.name]]
        return KubeWriteRequest(method: .POST, path: managed(ref.kind.path()), body: encode(namespace), contentType: "application/json")
    }

    /// A SelfSubjectAccessReview: may this user do it here.
    package static func review(_ access: KubeAccess, namespace: String?, name: String? = nil) -> KubeWriteRequest {
        let review: [String: Any] = [
            "apiVersion": "authorization.k8s.io/v1", "kind": "SelfSubjectAccessReview",
            "spec": ["resourceAttributes": KubeAccessReview.attributes(access, namespace: namespace, name: name)],
        ]
        return KubeWriteRequest(method: .POST, path: KubeAccessReview.path, body: encode(review), contentType: "application/json")
    }

    package static func path(_ ref: KubeObjectRef) -> String { ref.kind.path(namespace: ref.namespace, name: ref.name) }

    package static func managed(_ path: String) -> String { KubePath.query(path, [("fieldManager", fieldManager)]) }

    /// RFC 3339, as kubectl writes `restartedAt`.
    package static func stamp(_ date: Date) -> String { date.formatted(.iso8601) }

    package static func encode(_ object: Any) -> Data { (try? JSONSerialization.data(withJSONObject: object, options: [.sortedKeys])) ?? Data() }

    /// The kubectl command a write equals, for the confirmation (rule 3):
    /// `--context` and `-n` always, quoted for zsh. Nil for an eviction —
    /// no kubectl command evicts one pod (drain evicts this way).
    /// `job`: a trigger's Job name.
    package static func kubectl(
        _ verb: KubeWriteVerb, _ ref: KubeObjectRef, replicas: Int? = nil, job: String? = nil, resize: [KubeResize.Change] = [], discovery: KubeDiscovery? = nil,
        autoSync: KubeGitOps.ArgoAutoSync? = nil
    ) -> String? {
        let resource = KubectlLine.quoted(KubectlLine.resource(ref.kind, in: discovery))
        let name = KubectlLine.quoted(ref.name)
        let slash = KubectlLine.quoted(KubectlLine.resource(ref.kind, in: discovery) + "/" + ref.name)
        var words: [String]
        switch verb {
        case .delete, .recreate: words = ["kubectl", "delete", resource, name]
        case .forceDelete: words = ["kubectl", "delete", resource, name, "--grace-period=0", "--force"]
        case .removeFinalizers:
            words = ["kubectl", "patch", resource, name, "--type=json", "-p", KubectlLine.quoted(#"[{"op":"remove","path":"/metadata/finalizers"}]"#)]
        case .evict: return nil
        case .restart: words = ["kubectl", "rollout", "restart", KubectlLine.quoted(KubectlLine.resource(ref.kind, in: discovery) + "/" + ref.name)]
        case .scale:
            words = ["kubectl", "scale", slash, "--replicas=\(replicas ?? 0)"]
        case .resize:
            words = ["kubectl", "patch", resource, name, "--subresource", "resize", "-p", KubectlLine.quoted(KubeResize.patchText(resize))]
        case .pause: words = ["kubectl", "rollout", "pause", slash]
        case .resume: words = ["kubectl", "rollout", "resume", slash]
        case .trigger: words = ["kubectl", "create", "job", KubectlLine.quoted(job ?? ref.name + "-manual"), "--from=cronjob/" + KubectlLine.quoted(ref.name)]
        case .suspend, .unsuspend:
            // A merge patch, as it is sent: kubectl's default is a strategic one.
            words = ["kubectl", "patch", resource, name, "--type=merge", "-p", KubectlLine.quoted(#"{"spec":{"suspend":\#(verb == .suspend)}}"#)]
        case .cordon: words = ["kubectl", "cordon", name]
        case .uncordon: words = ["kubectl", "uncordon", name]
        case .createNamespace: words = ["kubectl", "create", "namespace", name]
        // Flux's CLI sets the same fields; Argo CD's refresh is the annotation.
        case .reconcile: return KubeGitOps.fluxLine("reconcile", ref)
        case .fluxSuspend: return KubeGitOps.fluxLine("suspend", ref)
        case .fluxResume: return KubeGitOps.fluxLine("resume", ref)
        case .refresh: return KubeGitOps.refreshLine(ref, discovery: discovery)
        case .hardRefresh: return KubeGitOps.refreshLine(ref, discovery: discovery, hard: true)
        case .terminateOperation: return KubeGitOps.patchLine(ref, discovery: discovery, type: "json", patch: KubeGitOps.terminatePatchText)
        case .autoSyncOff, .autoSyncOn:
            return KubeGitOps.patchLine(
                ref, discovery: discovery, type: "merge", patch: KubeGitOps.autoSyncPatchText(on: verb == .autoSyncOn, read: autoSync ?? KubeGitOps.ArgoAutoSync()))
        case .fluxForce: return KubeGitOps.fluxForceLine(ref)
        }
        words += ["--context", KubectlLine.quoted(ref.context)]
        if let namespace = ref.namespace { words += ["-n", KubectlLine.quoted(namespace)] }
        return words.joined(separator: " ")
    }
}

/// SelfSubjectAccessReview (decision 12): asked through a writable
/// context's socket — a read-only one's refuses every POST, and takes no
/// write anyway. Authoritative per verb; `SelfSubjectRulesReview` would
/// only be a hint. Pure.
package enum KubeAccessReview {
    package static let path = "/apis/authorization.k8s.io/v1/selfsubjectaccessreviews"

    /// `KubeAccess`'s resource, as kubectl names it (`deployments.apps/scale`),
    /// taken apart: resource, group, subresource.
    package static func attributes(_ access: KubeAccess, namespace: String?, name: String? = nil) -> [String: String] {
        let parts = access.resource.split(separator: "/", maxSplits: 1).map(String.init)
        let full = parts.first ?? access.resource
        var attributes = ["verb": access.verb]
        if let dot = full.firstIndex(of: ".") {
            attributes["resource"] = String(full[..<dot])
            attributes["group"] = String(full[full.index(after: dot)...])
        } else {
            attributes["resource"] = full
            attributes["group"] = ""
        }
        if parts.count > 1 { attributes["subresource"] = parts[1] }
        if let namespace, !namespace.isEmpty { attributes["namespace"] = namespace }
        if let name { attributes["name"] = name }
        return attributes
    }

    /// The review's answer: allowed, or not with the authorizer's reason.
    package static func parse(_ data: Data) -> KubeCanIAnswer {
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any], let status = object["status"] as? [String: Any] else {
            return .failed("The access review's answer couldn't be read.")
        }
        if status["allowed"] as? Bool == true { return .yes }
        let reason = [status["reason"] as? String, (status["evaluationError"] as? String).map { "evaluation error: \($0)" }]
            .compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: "; ")
        return .no(reason.isEmpty ? nil : reason)
    }
}

/// What a write's pre-read finds in an object's metadata alone
/// (`PartialObjectMetadata`: never a Secret's values): its finalizers,
/// its controller, whether it is being deleted.
/// An object's JSON as `KubeClient.specRead` hands it over: made by the
/// read and then only read, so it may cross to the caller's actor.
package struct KubeSpecRead: @unchecked Sendable {
    package let object: [String: Any]
}

package struct KubeObjectMeta: Equatable, Sendable {
    package var finalizers: [String] = []
    /// The owner with `controller: true`: `ReplicaSet web-7d9f`.
    package var controller: String?
    package var deleting = false

    package init(finalizers: [String] = [], controller: String? = nil, deleting: Bool = false) {
        self.finalizers = finalizers
        self.controller = controller
        self.deleting = deleting
    }

    package init(_ object: [String: Any]) {
        let metadata = object["metadata"] as? [String: Any] ?? [:]
        finalizers = metadata["finalizers"] as? [String] ?? []
        deleting = metadata["deletionTimestamp"] != nil
        let owners = metadata["ownerReferences"] as? [[String: Any]] ?? []
        if let owner = owners.first(where: { $0["controller"] as? Bool == true }), let kind = owner["kind"] as? String, let name = owner["name"] as? String {
            controller = "\(kind) \(name)"
        }
    }
}

/// What a namespace holds, as its delete warns of it: counts from Tables
/// of rows alone, per kind, and the kinds that couldn't be counted — a
/// 403 apart from any other failure. Only the kinds in `wanted`: said as
/// a lower bound, since custom resources, roles, policies… go with it
/// too. Pure.
package struct KubeNamespaceContents: Equatable, Sendable {
    package struct Count: Equatable, Sendable {
        package var kind: KubeResourceKind
        package var count: Int
        /// A further page without the server's count of it: "500+".
        package var atLeast = false

        package var said: String {
            "\(count)\(atLeast ? "+" : "") " + (count == 1 && !atLeast ? (kind.singular.isEmpty ? kind.resource : kind.singular) : kind.resource)
        }
    }

    package var counts: [Count] = []
    /// Kinds the server wouldn't list here (a 403): not said as none.
    package var forbidden: [String] = []
    /// Kinds whose list failed some other way (a timeout, a 5xx, the
    /// proxy gone): not said as none, nor as refused.
    package var uncounted: [String] = []

    /// The kinds counted, in this order, as far as the server serves them.
    package static let wanted = [
        "pods", "deployments.apps", "statefulsets.apps", "daemonsets.apps", "jobs.batch", "cronjobs.batch", "services", "ingresses.networking.k8s.io",
        "persistentvolumeclaims", "configmaps", "secrets", "serviceaccounts",
    ]

    /// The kinds to count; nil while what the server serves isn't known.
    package static func kinds(in discovery: KubeDiscovery?) -> [KubeResourceKind]? {
        guard let discovery else { return nil }
        return wanted.compactMap { name in discovery.kinds.first { $0.fullName == name && $0.namespaced && $0.canList } }
    }

    /// A kind's list failed: refused (a 403), or not answered.
    package mutating func failed(_ kind: KubeResourceKind, _ error: Error) {
        if (error as? KubeAPIError)?.isForbidden == true { forbidden.append(kind.resource) } else { uncounted.append(kind.resource) }
    }

    /// `Among the kinds Overterm counts, it holds 3 pods, 1 deployment and
    /// 2 secrets.` — and what it may hold besides.
    package var said: String {
        var text: String
        if counts.isEmpty {
            text = forbidden.isEmpty && uncounted.isEmpty ? "It holds none of the kinds Overterm counts." : "Overterm counted none of what it holds."
        } else {
            let parts = counts.map(\.said)
            text = "Among the kinds Overterm counts, it holds " + (parts.count == 1 ? parts[0] : parts.dropLast().joined(separator: ", ") + " and " + parts.last!) + "."
        }
        if !forbidden.isEmpty { text += " Not counted (not allowed to list): " + forbidden.joined(separator: ", ") + "." }
        if !uncounted.isEmpty { text += " Couldn't be counted: " + uncounted.joined(separator: ", ") + "." }
        return text + " Whatever else it holds — custom resources, roles, policies… — goes with it too."
    }
}

extension KubeClient {
    package static let metadataAccept = "application/json;as=PartialObjectMetadata;g=meta.k8s.io;v=v1"

    /// One write, refused here unless the connection's context is
    /// writable. Never retried: a 429 from an eviction is a
    /// PodDisruptionBudget saying no. The answer's body isn't kept — a
    /// deleted Secret's would carry its values.
    @discardableResult
    package func write(_ request: KubeWriteRequest) async throws -> Int {
        guard connection.writable else { throw KubeWriteRefused(reason: "This context is read-only: Overterm changes nothing here.") }
        let response: HTTPResponse
        do {
            response = try await connection.write(
                request.method, request.path, body: request.body, headers: [("Content-Type", request.contentType), ("Accept", "application/json")])
        } catch {
            throw Self.mapped(error, signIn: connection.signIn)
        }
        if (200..<300).contains(response.status) { return response.status }
        if let problem = KubeProxyProblem.classify(
            status: response.status, contentType: response.header("Content-Type"), text: String(decoding: response.body.prefix(4096), as: UTF8.self),
            stderr: "", signIn: connection.signIn)
        {
            throw problem
        }
        throw KubeAPIError.from(response)
    }

    /// Whether this user may do `access` in `namespace`: a
    /// SelfSubjectAccessReview through the (writable) context's socket.
    package func review(_ access: KubeAccess, namespace: String?, name: String? = nil) async -> KubeCanIAnswer {
        let request = KubeWrites.review(access, namespace: namespace, name: name)
        guard connection.writable else { return .failed("The context is read-only: its socket takes no access review.") }
        do {
            let response = try await connection.write(
                request.method, request.path, body: request.body, headers: [("Content-Type", request.contentType), ("Accept", "application/json")])
            guard (200..<300).contains(response.status) else {
                if let problem = KubeProxyProblem.classify(
                    status: response.status, contentType: response.header("Content-Type"),
                    text: String(decoding: response.body.prefix(4096), as: UTF8.self), stderr: "", signIn: connection.signIn)
                {
                    return .failed(problem.reason)
                }
                return .failed(KubeAPIError.from(response).message)
            }
            return KubeAccessReview.parse(response.body)
        } catch {
            return .failed(KubernetesModel.said(Self.mapped(error, signIn: connection.signIn)))
        }
    }

    /// An object's metadata alone — its finalizers, its owner — never its
    /// data: a Secret's values stay unread.
    package func metadata(_ ref: KubeObjectRef) async throws -> KubeObjectMeta {
        let response = try await get(KubeWrites.path(ref), accept: Self.metadataAccept)
        return KubeObjectMeta((try? JSONSerialization.jsonObject(with: response.body) as? [String: Any]) ?? [:])
    }

    /// An object whole, as JSON — only for the kinds whose writes need
    /// their spec (a Deployment, a CronJob, a node), never a Secret.
    package func spec(_ ref: KubeObjectRef) async throws -> [String: Any] {
        guard !(ref.kind.group.isEmpty && ref.kind.resource == "secrets") else { throw KubeWriteRefused(reason: "A Secret is never read for a write.") }
        let object = try await object(ref.kind, namespace: ref.namespace, name: ref.name)
        return (try? JSONSerialization.jsonObject(with: object.data) as? [String: Any]) ?? [:]
    }

    /// `spec`, read for the main actor: the JSON handed over whole, never
    /// shared with the read that made it.
    package func specRead(_ ref: KubeObjectRef) async throws -> KubeSpecRead {
        KubeSpecRead(object: try await spec(ref))
    }

    /// How many objects of `kind` a namespace holds: one Table page of
    /// rows alone (`includeObject=None`, so not a Secret's metadata
    /// either), and the server's count of the rest (`remainingItemCount`).
    package func count(_ kind: KubeResourceKind, in namespace: String, limit: Int = 500) async throws -> KubeNamespaceContents.Count {
        let path = KubePath.query(kind.path(namespace: namespace), [("limit", String(limit)), ("includeObject", "None")])
        let page = try KubeTableReader.read(try await get(path, accept: Self.tableAccept).body, namespace: namespace, kind: kind)
        let more = page.continueToken != nil
        return KubeNamespaceContents.Count(kind: kind, count: page.rows.count + (page.remainingItemCount ?? 0), atLeast: more && page.remainingItemCount == nil)
    }

    /// What a namespace holds, kind by kind — what its delete takes with
    /// it; nil while the context's discovery isn't known. A row each, with
    /// the server's count of the rest; a page of 500 only where the
    /// server gives no count.
    package func contents(of namespace: String, discovery: KubeDiscovery?) async -> KubeNamespaceContents? {
        guard let kinds = KubeNamespaceContents.kinds(in: discovery) else { return nil }
        var contents = KubeNamespaceContents()
        for kind in kinds {
            do {
                var count = try await count(kind, in: namespace, limit: 1)
                if count.atLeast { count = try await self.count(kind, in: namespace) }
                if count.count > 0 { contents.counts.append(count) }
            } catch {
                contents.failed(kind, error)
            }
        }
        return contents
    }

    /// What the `scale` subresource says the replicas are.
    package func replicas(_ ref: KubeObjectRef) async throws -> Int {
        let response = try await get(KubeWrites.path(ref) + "/scale")
        let object = (try? JSONSerialization.jsonObject(with: response.body) as? [String: Any]) ?? [:]
        return ((object["spec"] as? [String: Any])?["replicas"] as? NSNumber)?.intValue ?? 0
    }
}

/// A write's error said plainly — the API's 403, 404, 409, 422, an
/// eviction's 429 — or what it did. Pure.
package enum KubeWriteOutcome {
    /// `pod shop/web-7d9`, `deployment shop/web`, `node fake-node-1`.
    package static func spoken(_ ref: KubeObjectRef) -> String {
        let kind = ref.kind.kind.isEmpty ? ref.kind.singular : ref.kind.kind.lowercased()
        return "\(kind) \(ref.namespace.map { "\($0)/" } ?? "")\(ref.name)"
    }

    package static func done(_ verb: KubeWriteVerb, _ ref: KubeObjectRef, from: Int? = nil, replicas: Int? = nil, job: String? = nil) -> String {
        let object = spoken(ref)
        switch verb {
        case .pause: return "Paused \(object)'s rollout in \(ref.context)."
        case .resume: return "Resumed \(object)'s rollout in \(ref.context)."
        case .trigger: return "Triggered \(object) in \(ref.context): job \(ref.namespace.map { "\($0)/" } ?? "")\(job ?? "?") made."
        case .suspend: return "Suspended \(object) in \(ref.context): no Job is scheduled until it is resumed."
        case .unsuspend: return "Resumed \(object)'s schedule in \(ref.context)."
        case .cordon: return "Cordoned \(object) in \(ref.context): no new pod is scheduled on it."
        case .uncordon: return "Uncordoned \(object) in \(ref.context)."
        case .createNamespace: return "Made namespace \(ref.name) in \(ref.context)."
        case .reconcile: return "Asked Flux to reconcile \(object) in \(ref.context): its status.lastHandledReconcileAt says when it has."
        case .fluxSuspend: return "Suspended Flux's reconciliation of \(object) in \(ref.context)."
        case .fluxResume: return "Resumed Flux's reconciliation of \(object) in \(ref.context): a reconcile is asked at once."
        case .refresh: return "Asked Argo CD to refresh \(object) in \(ref.context): it compares it with its source again."
        case .hardRefresh: return "Asked Argo CD to hard refresh \(object) in \(ref.context): it renders its manifests again and compares them."
        case .terminateOperation: return "Asked Argo CD to terminate \(object)'s operation in \(ref.context): its phase says Terminating until it stops."
        case .autoSyncOff: return "Turned off auto-sync of \(object) in \(ref.context): Argo CD syncs it only when asked."
        case .autoSyncOn: return "Turned on auto-sync of \(object) in \(ref.context): Argo CD syncs it from git when it is out of sync."
        case .fluxForce: return "Asked Flux to force \(object)'s next install or upgrade in \(ref.context): a reconcile is asked at once."
        case .delete: return "Deleted \(object) in \(ref.context)."
        case .recreate: return "Deleted \(object) in \(ref.context): its controller makes it again."
        case .forceDelete: return "Force deleted \(object) in \(ref.context)."
        case .removeFinalizers: return "Removed \(object)'s finalizers in \(ref.context)."
        case .evict: return "Evicted \(object) in \(ref.context)."
        case .restart: return "Restarted \(object)'s rollout in \(ref.context)."
        case .scale:
            let to = replicas.map(String.init) ?? "?"
            return "Scaled \(object) " + (from.map { "from \($0) " } ?? "") + "to \(to) in \(ref.context)."
        case .resize: return "Resized \(object) in place in \(ref.context): the kubelet applies it — its PodResizePending condition says if it can't."
        }
    }

    package static func failed(_ verb: KubeWriteVerb, _ ref: KubeObjectRef, _ error: Error) -> String {
        let object = spoken(ref)
        if let refused = error as? KubeWriteRefused { return refused.reason }
        if let problem = error as? KubeProxyProblem { return "\(object): \(problem.reason)" }
        guard let api = error as? KubeAPIError else { return "Couldn't \(verb.label.lowercased()) \(object): \(error.localizedDescription)" }
        switch api.status {
        case 403: return "\(ref.context) refused it — you may not \(verb.label.lowercased()) \(object): \(api.message)"
        case 404: return "\(object) isn't there any more: nothing to \(verb.label.lowercased())."
        case 409 where verb == .createNamespace: return "\(object) is there already: \(api.message)"
        case 409 where verb == .trigger: return "That Job's name is taken already: \(api.message) — trigger it again."
        case 409: return "\(object) changed meanwhile: \(api.message) — look again and retry."
        case 422: return "The cluster wouldn't take it: \(api.message)"
        case 429 where verb == .evict:
            return "A PodDisruptionBudget doesn't allow evicting \(object) now: \(api.message) — try later, or delete it."
        case 429: return "The cluster is busy (429): \(api.message) — try again."
        default: return "Couldn't \(verb.label.lowercased()) \(object) (HTTP \(api.status)): \(api.message)"
        }
    }
}

/// What the confirmation says (rule 3): the context and namespace —
/// production in capitals —, the object, what will happen, the kubectl
/// command it equals, what it warns of, and the name to type where rule 4
/// says. Its answer is checked here, not in the window. Pure.
package struct KubeWriteConfirmation: Equatable, Sendable {
    /// The request's verb; nil for a write that runs as kubectl in a tab (`KubeTabWrite`).
    package var verb: KubeWriteVerb?
    package var title: String
    /// The context and namespace, drawn on their own line — in production's
    /// red on production (`WriteConfirmation`).
    package var scope: String
    package var detail: String
    package var button: String
    /// The name to type before the button counts; nil when none is asked.
    package var typedName: String?
    package var production: Bool
    package var kubectl: String?
    /// The image a debug container or a node shell runs, prefilled in a
    /// field of its own — the settings' — and editable; nil, no field.
    /// What comes back is checked as an image reference before anything
    /// runs (`KubeTabWrite.image(from:)`).
    package var image: String? = nil
    /// It deletes, or overwrites what can't be had back (D-1): Return is
    /// Cancel's until the typed name, where one is asked, matches.
    package var destroys = false

    /// How a production scope begins, wherever one is asked.
    package static let productionMark = WriteConfirmation.productionMark

    /// Whether what was typed confirms it.
    package func accepts(_ typed: String) -> Bool {
        guard let typedName else { return true }
        return typed.trimmingCharacters(in: .whitespacesAndNewlines) == typedName
    }

    /// `from`/`to`: a scale's replicas; `meta`: what the pre-read found;
    /// `note`: a warning said beside the rule's — never one that guards
    /// (an Argo CD app's object opened from its detail: Argo CD may undo it).
    package static func make(
        _ verb: KubeWriteVerb, _ ref: KubeObjectRef, context: KubeContext, rule: KubeWriteRule, from: Int? = nil, to: Int? = nil,
        meta: KubeObjectMeta? = nil, job: String? = nil, contents: KubeNamespaceContents? = nil, resize: [KubeResize.Change] = [],
        discovery: KubeDiscovery? = nil, note: String? = nil, autoSync: KubeGitOps.ArgoAutoSync? = nil
    ) -> KubeWriteConfirmation {
        let object = KubeWriteOutcome.spoken(ref)
        let place = (context.isProduction ? productionMark : "") + context.name + " · " + (ref.namespace.map { "namespace \($0)" } ?? "cluster-wide")
        let title: String
        let what: String
        let button: String
        switch verb {
        case .delete where KubeWriteCheck.isNamespace(ref.kind):
            title = "Delete \(object) and everything in it?"
            what = contents?.said ?? "What it holds wasn't counted."
            button = "Delete Namespace"
        case .delete:
            title = "Delete \(object)?"
            what =
                "It is deleted in the background: what it owns goes after it."
                + (ref.kind.group.isEmpty && ref.kind.resource == "pods" ? " The pod stops after its grace period." : "")
            button = "Delete"
        case .pause:
            title = "Pause \(object)'s rollout?"
            what = "A change to its pod template no longer rolls out until it is resumed (spec.paused); its pods keep running."
            button = "Pause"
        case .resume:
            title = "Resume \(object)'s rollout?"
            what = "A pod template changed while it was paused rolls out now."
            button = "Resume"
        case .trigger:
            title = "Trigger \(object) now?"
            what =
                "Job \(job ?? "?") is made from its jobTemplate, owned by the CronJob and marked "
                + "\(KubeWrites.instantiate)=manual, as kubectl create job --from makes it. Its schedule is unchanged."
            button = "Trigger"
        case .suspend:
            title = "Suspend \(object)?"
            what = "No Job is scheduled until it is resumed; Jobs running now go on."
            button = "Suspend"
        case .unsuspend:
            title = "Resume \(object)'s schedule?"
            what = "Its next run is scheduled again. A run it missed while suspended may start at once, within its startingDeadlineSeconds."
            button = "Resume"
        case .cordon:
            title = "Cordon \(object)?"
            what = "No new pod is scheduled on it (spec.unschedulable); the pods on it keep running — drain evicts them."
            button = "Cordon"
        case .uncordon:
            title = "Uncordon \(object)?"
            what = "Pods may be scheduled on it again."
            button = "Uncordon"
        case .createNamespace:
            title = "Create \(object)?"
            what = "An empty namespace, nothing but its name."
            button = "Create"
        case .recreate:
            title = "Delete \(object) so it is made again?"
            what =
                meta?.controller.map { "Its \($0) makes a new pod in its place, after this one's grace period." }
                ?? "It has no controller: nothing makes it again once it is deleted."
            button = "Delete Pod"
        case .forceDelete:
            title = "Force delete \(object)?"
            what = "It goes at once: no grace period."
            button = "Force Delete"
        case .removeFinalizers:
            title = "Remove \(object)'s finalizers?"
            what = "Its finalizers: " + (meta?.finalizers.joined(separator: ", ") ?? "—") + "." + (meta?.deleting == true ? " It is being deleted: it goes at once." : "")
            button = "Remove Finalizers"
        case .evict:
            title = "Evict \(object)?"
            what = "Through the eviction subresource, as kubectl drain does: it goes only if its PodDisruptionBudgets allow it now."
            button = "Evict"
        case .restart:
            title = "Restart \(object)'s rollout?"
            what = "Its pods are replaced as a rollout replaces them (the template's \(KubeWrites.restartedAt) annotation, as kubectl rollout restart sets it)."
            button = "Restart"
        case .scale:
            title = "Scale \(object)" + (from.map { " from \($0)" } ?? "") + " to \(to ?? 0) replicas?"
            what = to == 0 ? "Every one of its pods stops." : "Its controller adds or removes pods to match."
            button = "Scale"
        case .resize:
            title = "Resize \(object) in place?"
            what = "Its containers' resources change without the pod being made again:\n" + KubeResize.said(resize)
            button = "Resize"
        case .reconcile:
            title = "Reconcile \(object) now?"
            what =
                "Flux's controller is asked to reconcile it at once rather than at its next interval — the \(KubeGitOps.requestedAt) "
                + "annotation set to now, as flux reconcile sets it"
                + (KubeGitOps.flux(ref.kind)?.isSource == true
                    ? ": its source is fetched again." : ". Its source isn't fetched first: Reconcile with Source in a Tab does that.")
            button = "Reconcile"
        case .fluxSuspend:
            title = "Suspend Flux's reconciliation of \(object)?"
            what =
                (KubeGitOps.flux(ref.kind)?.isSource == true
                    ? "Flux fetches nothing more from it until it is resumed; what it feeds keeps the revision it has."
                    : "Flux applies nothing more to it until it is resumed; what it made keeps running.")
                + " spec.suspend set true, as flux suspend sets it."
            button = "Suspend"
        case .fluxResume:
            title = "Resume Flux's reconciliation of \(object)?"
            what =
                "spec.suspend set false and a reconcile asked at once (\(KubeGitOps.requestedAt)), as flux resume does: "
                + "what changed in its source meanwhile is applied now."
            button = "Resume"
        case .refresh:
            title = "Refresh \(object)?"
            what =
                "Argo CD compares it with its source again now rather than at its next poll — the \(KubeGitOps.refresh)=normal annotation, "
                + "which Argo CD takes away once done. Nothing is synced: Sync in a Tab does that."
            button = "Refresh"
        case .hardRefresh:
            title = "Hard refresh \(object)?"
            what =
                "Argo CD renders its manifests again, its repo server's cache skipped, and compares them with what runs — the \(KubeGitOps.refresh)=hard "
                + "annotation, as argocd app get --hard-refresh sets it. Nothing is synced."
            button = "Hard Refresh"
        case .terminateOperation:
            title = "Terminate \(object)'s operation?"
            what =
                "Its running operation's phase is set to Terminating, as argocd app terminate-op does: Argo CD stops it and applies nothing more of it. "
                + "Nothing applied so far is undone."
            button = "Terminate"
        case .autoSyncOff:
            title = "Turn off auto-sync of \(object)?"
            what =
                "spec.syncPolicy.automated"
                + (autoSync?.settings.map { " (with its \($0))" } ?? "")
                + " is taken away, as argocd app set --sync-policy none does: Argo CD then syncs it only when asked."
            button = "Turn Off"
        case .autoSyncOn:
            title = "Turn on auto-sync of \(object)?"
            what =
                autoSync?.present == true
                ? "spec.syncPolicy.automated.enabled is set true again, its prune and self-heal as they were."
                : "spec.syncPolicy.automated is set, empty, as argocd app set --sync-policy automated sets it: prune and self-heal off."
            button = "Turn On"
        case .fluxForce:
            title = "Force \(object)'s next install or upgrade?"
            what =
                "The \(KubeGitOps.forceAt) and \(KubeGitOps.requestedAt) annotations set to now, as flux reconcile helmrelease --force sets them: "
                + "helm-controller installs or upgrades it once, whatever its remediation says."
            button = "Force"
        }
        var lines = [what]
        if let warning = rule.warning { lines.append("⚠︎ " + warning) }
        if let note { lines.append("⚠︎ " + note) }
        let kubectl = KubeWrites.kubectl(verb, ref, replicas: to, job: job, resize: resize, discovery: discovery, autoSync: autoSync)
        lines.append(kubectl.map { "Equals: \($0)" } ?? "kubectl drain evicts this way; no kubectl command evicts one pod.")
        let typed = rule.typedName ? ref.name : nil
        if let typed { lines.append("Type \(typed) to confirm.") }
        return KubeWriteConfirmation(
            verb: verb, title: title, scope: place, detail: lines.joined(separator: "\n"), button: button, typedName: typed, production: context.isProduction,
            kubectl: kubectl, destroys: verb.destroys)
    }
}

/// How the last write stands, as the page says it.
package enum KubeWriteStatus: Equatable {
    case working(String)
    case done(String)
    case failed(String)

    package var text: String {
        switch self {
        case .working(let text), .done(let text), .failed(let text): text
        }
    }

    package var isFailure: Bool { if case .failed = self { true } else { false } }
    package var isWorking: Bool { if case .working = self { true } else { false } }

    /// What VoiceOver is told once a write ends: its outcome as the page
    /// says it — names and counts the app wrote, never a value —, a
    /// failure first in line. Nothing while it works.
    package var announcement: (String, Announcer.Priority)? {
        switch self {
        case .working: nil
        case .done(let text): (text, .medium)
        case .failed(let text): (text, .high)
        }
    }
}

/// A new namespace's name, checked as the API server checks it: an RFC
/// 1123 DNS label — lowercase letters, digits and `-`, starting and ending
/// with a letter or digit, at most 63 characters. Pure.
package enum KubeNamespaceName {
    /// Why `name` won't do; nil when it will.
    package static func problem(_ name: String) -> String? {
        if name.isEmpty { return "A name, please." }
        if name.count > 63 { return "At most 63 characters (this is \(name.count))." }
        let allowed = Set("abcdefghijklmnopqrstuvwxyz0123456789-")
        if let bad = name.first(where: { !allowed.contains($0) }) {
            return bad.isUppercase
                ? "Lowercase only: \(name.lowercased())?" : "Only lowercase letters, digits and - (not \(bad == " " ? "a space" : "“\(bad)”"))."
        }
        if name.hasPrefix("-") || name.hasSuffix("-") { return "It must start and end with a letter or a digit." }
        return nil
    }
}

/// `N`: a new namespace's name, before the write is asked for.
package struct KubeNamespaceDraft: Equatable {
    /// The context it is made in: the one shown as the sheet opened.
    package var context: String
    package var name = ""
    /// Why what is typed won't do.
    package var problem: String?
}
