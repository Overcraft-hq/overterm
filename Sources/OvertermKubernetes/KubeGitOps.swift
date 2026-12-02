import Foundation

/// Flux's and Argo CD's verbs (stage 4 — docs/design/kubernetes/analysis.md,
/// 2.23, decision 24): what their own CLIs set, as patches of Overterm's
/// through the page's one guard path — Flux's suspend, resume and
/// reconcile on Kustomizations, HelmReleases and Sources; Argo CD's
/// refresh on an Application. Each a merge patch (a custom resource takes
/// no strategic one), `fieldManager=overterm`. A sync is Argo CD's own:
/// `argocd` in a tab (`KubeTabWrite.argoSync`), as a reconcile with its
/// source is `flux` in one. Pure.
package enum KubeGitOps {
    /// What `flux reconcile` and `flux resume` set to now: the controller
    /// reconciles at once, and says it did in `status.lastHandledReconcileAt`.
    package static let requestedAt = "reconcile.fluxcd.io/requestedAt"
    /// What `argocd app get --refresh` sets: Argo CD compares the
    /// Application with its source again, then takes the annotation away.
    package static let refresh = "argocd.argoproj.io/refresh"

    /// A Flux kind: what `flux` calls it, and whether `--with-source` is
    /// one of its reconcile's flags.
    package struct Flux: Equatable, Sendable {
        /// `kustomization`, `helmrelease`, `source git`.
        package var words: [String]
        package var withSource: Bool

        package var isSource: Bool { words.first == "source" }
    }

    /// The Flux kinds the verbs take, by group and resource.
    package static let fluxKinds: [String: Flux] = [
        "kustomizations.kustomize.toolkit.fluxcd.io": Flux(words: ["kustomization"], withSource: true),
        "helmreleases.helm.toolkit.fluxcd.io": Flux(words: ["helmrelease"], withSource: true),
        "gitrepositories.source.toolkit.fluxcd.io": Flux(words: ["source", "git"], withSource: false),
        "helmrepositories.source.toolkit.fluxcd.io": Flux(words: ["source", "helm"], withSource: false),
        "helmcharts.source.toolkit.fluxcd.io": Flux(words: ["source", "chart"], withSource: false),
        "ocirepositories.source.toolkit.fluxcd.io": Flux(words: ["source", "oci"], withSource: false),
        "buckets.source.toolkit.fluxcd.io": Flux(words: ["source", "bucket"], withSource: false),
    ]

    package static func flux(_ kind: KubeResourceKind) -> Flux? { fluxKinds[kind.fullName] }

    /// Flux's sources (GitRepository, OCIRepository, HelmRepository,
    /// Bucket, HelmChart): their `spec.url` can carry credentials.
    package static func isFluxSource(_ kind: KubeResourceKind) -> Bool { kind.group == "source.toolkit.fluxcd.io" }

    package static func isArgoApplication(_ kind: KubeResourceKind) -> Bool { kind.group == "argoproj.io" && kind.resource == "applications" }

    // MARK: Requests

    /// `flux suspend`: `spec.suspend` true.
    package static func suspend(_ ref: KubeObjectRef) -> KubeWriteRequest { patch(ref, ["spec": ["suspend": true]]) }

    /// `flux resume`: `spec.suspend` false and a reconcile asked at once.
    package static func resume(_ ref: KubeObjectRef, at date: Date) -> KubeWriteRequest {
        patch(ref, ["metadata": ["annotations": [requestedAt: KubeWrites.stamp(date)]], "spec": ["suspend": false]])
    }

    /// `flux reconcile`, without waiting: the annotation set to now.
    package static func reconcile(_ ref: KubeObjectRef, at date: Date) -> KubeWriteRequest {
        patch(ref, ["metadata": ["annotations": [requestedAt: KubeWrites.stamp(date)]]])
    }

    /// Argo CD's normal refresh: the Application compared with its source again (no sync).
    package static func refresh(_ ref: KubeObjectRef) -> KubeWriteRequest { patch(ref, ["metadata": ["annotations": [refresh: "normal"]]]) }

    /// Argo CD's hard refresh (`argocd app get --hard-refresh`): the
    /// manifests rendered again, its repo server's cache skipped.
    package static func hardRefresh(_ ref: KubeObjectRef) -> KubeWriteRequest { patch(ref, ["metadata": ["annotations": [refresh: "hard"]]]) }

    /// `flux reconcile helmrelease --force`: a one-off install or upgrade,
    /// whatever its remediation says — `forceAt` and `requestedAt` the same
    /// token, as helm-controller asks.
    package static let forceAt = "reconcile.fluxcd.io/forceAt"

    package static func force(_ ref: KubeObjectRef, at date: Date) -> KubeWriteRequest {
        let stamp = KubeWrites.stamp(date)
        return patch(ref, ["metadata": ["annotations": [requestedAt: stamp, forceAt: stamp]]])
    }

    /// Argo CD's Terminate Operation, as its server does it: the running
    /// operation's phase set to `Terminating`, which the controller acts
    /// on. A JSON patch that tests it is still `Running` first, so one that
    /// ended meanwhile fails (422) rather than being marked again.
    package static func terminate(_ ref: KubeObjectRef) -> KubeWriteRequest {
        let operations: [[String: Any]] = [
            ["op": "test", "path": "/status/operationState/phase", "value": "Running"],
            ["op": "replace", "path": "/status/operationState/phase", "value": "Terminating"],
        ]
        return KubeWriteRequest(method: .PATCH, path: KubeWrites.managed(KubeWrites.path(ref)), body: KubeWrites.encode(operations), contentType: KubeWrites.jsonPatch)
    }

    /// Auto-sync turned off — `spec.syncPolicy.automated` taken away, as
    /// `argocd app set --sync-policy none` does — or on: `enabled: true`
    /// where Argo CD 3's `enabled: false` turned it off (its prune and
    /// self-heal kept), else `automated: {}` as `argocd app set
    /// --sync-policy automated` sets it.
    package static func autoSync(_ ref: KubeObjectRef, on: Bool, read: ArgoAutoSync) -> KubeWriteRequest {
        let automated: [String: Any] = ["automated": autoSyncValue(on: on, read: read)]
        let body: [String: Any] = ["spec": ["syncPolicy": automated]]
        return patch(ref, body)
    }

    private static func autoSyncValue(on: Bool, read: ArgoAutoSync) -> Any {
        guard on else { return NSNull() }
        let enabled: [String: Any] = ["enabled": true]
        return read.present ? enabled : [String: Any]()
    }

    /// The merge patch an auto-sync change is, as `kubectl patch` would be typed.
    package static func autoSyncPatchText(on: Bool, read: ArgoAutoSync) -> String {
        guard on else { return #"{"spec":{"syncPolicy":{"automated":null}}}"# }
        return read.present ? #"{"spec":{"syncPolicy":{"automated":{"enabled":true}}}}"# : #"{"spec":{"syncPolicy":{"automated":{}}}}"#
    }

    /// An Application's auto-sync as read: whether `automated` is there,
    /// on (unless Argo CD 3's `enabled: false`), and its prune and self-heal.
    package struct ArgoAutoSync: Equatable, Sendable {
        package var present = false
        package var enabled = false
        package var prune = false
        package var selfHeal = false

        package init(present: Bool = false, enabled: Bool = false, prune: Bool = false, selfHeal: Bool = false) {
            self.present = present
            self.enabled = enabled
            self.prune = prune
            self.selfHeal = selfHeal
        }

        package init(_ object: [String: Any]) {
            let policy = ((object["spec"] as? [String: Any])?["syncPolicy"] as? [String: Any]) ?? [:]
            guard let automated = policy["automated"] as? [String: Any] else { return }
            present = true
            enabled = (automated["enabled"] as? Bool) != false
            prune = (automated["prune"] as? Bool) == true
            selfHeal = (automated["selfHeal"] as? Bool) == true
        }

        /// `prune and self-heal`, `prune`, nil.
        package var settings: String? {
            let on = [prune ? "prune" : nil, selfHeal ? "self-heal" : nil].compactMap { $0 }
            return on.isEmpty ? nil : on.joined(separator: " and ")
        }
    }

    /// The phase of an Application's operation while one is going
    /// (`Running`, `Terminating`); nil when none is.
    package static func operationGoing(_ object: [String: Any]) -> String? {
        let phase = (((object["status"] as? [String: Any])?["operationState"] as? [String: Any])?["phase"] as? String) ?? ""
        return ["Running", "Terminating"].contains(phase) ? phase : nil
    }

    private static func patch(_ ref: KubeObjectRef, _ body: [String: Any]) -> KubeWriteRequest {
        KubeWriteRequest(method: .PATCH, path: KubeWrites.managed(KubeWrites.path(ref)), body: KubeWrites.encode(body), contentType: KubeWrites.mergePatch)
    }

    // MARK: What each equals

    /// `flux suspend kustomization web --context C -n NS`: the Flux CLI's
    /// command that sets the same fields. Nil for a kind Flux's CLI doesn't name.
    package static func fluxLine(_ action: String, _ ref: KubeObjectRef) -> String? {
        guard let flux = flux(ref.kind) else { return nil }
        var words = ["flux", action] + flux.words + [KubectlLine.quoted(ref.name), "--context", KubectlLine.quoted(ref.context)]
        if let namespace = ref.namespace { words += ["-n", KubectlLine.quoted(namespace)] }
        return words.joined(separator: " ")
    }

    /// The annotation Argo CD's refresh is, as kubectl would set it; `hard`, a hard refresh's.
    package static func refreshLine(_ ref: KubeObjectRef, discovery: KubeDiscovery?, hard: Bool = false) -> String {
        var words = [
            "kubectl", "annotate", KubectlLine.quoted(KubectlLine.resource(ref.kind, in: discovery)), KubectlLine.quoted(ref.name),
            "\(refresh)=\(hard ? "hard" : "normal")", "--overwrite", "--context", KubectlLine.quoted(ref.context),
        ]
        if let namespace = ref.namespace { words += ["-n", KubectlLine.quoted(namespace)] }
        return words.joined(separator: " ")
    }

    /// `kubectl patch applications.argoproj.io 'web' --type=… -p '…' --context 'C' -n 'NS'`.
    package static func patchLine(_ ref: KubeObjectRef, discovery: KubeDiscovery?, type: String, patch: String) -> String {
        var words = [
            "kubectl", "patch", KubectlLine.quoted(KubectlLine.resource(ref.kind, in: discovery)), KubectlLine.quoted(ref.name), "--type=\(type)", "-p",
            KubectlLine.quoted(patch), "--context", KubectlLine.quoted(ref.context),
        ]
        if let namespace = ref.namespace { words += ["-n", KubectlLine.quoted(namespace)] }
        return words.joined(separator: " ")
    }

    /// Terminate Operation's JSON patch, as `kubectl patch` would be typed.
    package static let terminatePatchText =
        #"[{"op":"test","path":"/status/operationState/phase","value":"Running"},{"op":"replace","path":"/status/operationState/phase","value":"Terminating"}]"#

    /// `flux reconcile helmrelease 'web' --force --context 'C' -n 'NS'`.
    package static func fluxForceLine(_ ref: KubeObjectRef) -> String? {
        guard let line = fluxLine("reconcile", ref), let name = flux(ref.kind)?.words.last else { return nil }
        return line.replacingOccurrences(of: "\(name) \(KubectlLine.quoted(ref.name)) ", with: "\(name) \(KubectlLine.quoted(ref.name)) --force ")
    }

    /// Why a reconcile isn't asked of a suspended one.
    package static func suspended(_ object: String) -> String {
        "\(object) is suspended: Flux reconciles nothing until it is resumed — Resume Reconciliation asks for one at once."
    }

    // MARK: argocd and flux in a tab

    /// argocd's settings from the shell that would send a sync to an Argo
    /// CD server rather than the cluster the confirmation named — taken off
    /// for the one command, as helm's are (`KubeHelmWrite.unsetForWrites`).
    package static let argoUnset = ["ARGOCD_SERVER", "ARGOCD_AUTH_TOKEN", "ARGOCD_OPTS"]

    /// `env -u ARGOCD_SERVER … argocd app sync 'web' --app-namespace 'team-a' --core --kube-context 'C'`:
    /// core mode, so argocd reaches the cluster by the context — not an
    /// Argo CD server it may be logged in to. Core mode takes Argo CD's own
    /// namespace (argocd-cm, argocd-secret, the repositories' and clusters'
    /// secrets) from the context's, so the tab is pinned to that one
    /// (`argoNamespace`); the Application's is `--app-namespace`.
    package static func argoSyncLine(app: String, namespace: String, context: String) -> String {
        let q = KubeCommands.quoted
        return
            (["env"] + argoUnset.flatMap { ["-u", $0] } + [
                "argocd", "app", "sync", q(app), "--app-namespace", q(namespace), "--core", "--kube-context", q(context),
            ]).joined(separator: " ")
    }

    /// `env -u ARGOCD_SERVER … argocd app rollback 'web' 7 --app-namespace 'team-a' --core --kube-context 'C'`:
    /// Argo CD's own rollback to history entry `id`, in core mode as a sync is.
    package static func argoRollbackLine(app: String, id: Int, namespace: String, context: String) -> String {
        let q = KubeCommands.quoted
        return
            (["env"] + argoUnset.flatMap { ["-u", $0] } + [
                "argocd", "app", "rollback", q(app), String(id), "--app-namespace", q(namespace), "--core", "--kube-context", q(context),
            ]).joined(separator: " ")
    }

    /// One entry of an Application's `status.history` a rollback can go to:
    /// its id, the revision(s) it deployed, when. Never its `source(s)`.
    package struct ArgoHistoryEntry: Equatable, Sendable {
        package var id: Int
        package var revisions: [String]
        package var deployedAt: Date?

        /// `entry 7 — a1b2c3d · 3h ago`.
        package func label(now: Date) -> String {
            var text = "Entry \(id)"
            if !revisions.isEmpty { text += " — " + revisions.map(KubeGitOpsRevision.shown).joined(separator: " · ") }
            if let deployedAt { text += " · \(KubeAge.format(max(0, now.timeIntervalSince(deployedAt)))) ago" }
            return text
        }

        /// `entry 7 (a1b2c3d)`.
        package var spoken: String {
            "entry \(id)" + (revisions.isEmpty ? "" : " (" + revisions.map(KubeGitOpsRevision.shown).joined(separator: " · ") + ")")
        }
    }

    /// The entries a rollback may go to, newest first: every one with an id
    /// but the newest — what runs now — at most `limit`.
    package static func rollbackChoices(_ object: [String: Any], limit: Int = 10) -> [ArgoHistoryEntry] {
        let history = ((object["status"] as? [String: Any])?["history"] as? [[String: Any]]) ?? []
        let entries = history.compactMap { entry -> ArgoHistoryEntry? in
            guard let id = (entry["id"] as? NSNumber)?.intValue else { return nil }
            let revisions = (entry["revisions"] as? [String]) ?? [(entry["revision"] as? String)].compactMap { $0 }.filter { !$0.isEmpty }
            return ArgoHistoryEntry(id: id, revisions: revisions, deployedAt: (entry["deployedAt"] as? String).flatMap(KubeTime.date))
        }
        return Array(entries.dropLast().reversed().prefix(limit))
    }

    /// Why a rollback isn't run while auto-sync is on: argocd refuses it,
    /// and Argo CD would sync back to git at once.
    package static let rollbackAutoSync =
        "Auto-sync is on: Argo CD would sync it straight back to git, and argocd refuses a rollback while it is — turn auto-sync off first."

    // MARK: Argo CD's own namespace

    /// Where Argo CD keeps its settings when nothing says otherwise.
    package static let argoDefaultNamespace = "argocd"
    /// The ConfigMap an Argo CD install keeps its settings in: its namespace is the install's.
    package static let argoConfigMap = "argocd-cm"

    /// Argo CD's control-plane namespace for an Application in
    /// `application`, from the namespaces an `argocd-cm` was found in:
    /// the Application's own when it holds one (Argo CD's usual layout),
    /// else the one install, else `argocd` among several, else the first;
    /// `argocd` when none was found (the list refused, or none there).
    package static func argoNamespace(installs: [String], application: String) -> String {
        let found = Array(Set(installs.filter { !$0.isEmpty })).sorted()
        if found.contains(application) { return application }
        if found.contains(argoDefaultNamespace) || found.isEmpty { return argoDefaultNamespace }
        return found[0]
    }

    // MARK: Flux's sources

    /// The source `flux reconcile … --with-source` annotates before the
    /// object itself: its kind, as the access review names it, and where.
    package struct FluxSource: Equatable, Sendable {
        package var kind: String
        /// `gitrepositories.source.toolkit.fluxcd.io`.
        package var resource: String
        package var name: String
        package var namespace: String

        /// `gitrepository flux-system/acme-shop`.
        package var spoken: String { "\(kind.lowercased()) \(namespace)/\(name)" }
    }

    /// Flux's source kinds, by `kind`.
    package static let sourceResources: [String: String] = [
        "GitRepository": "gitrepositories.source.toolkit.fluxcd.io",
        "OCIRepository": "ocirepositories.source.toolkit.fluxcd.io",
        "Bucket": "buckets.source.toolkit.fluxcd.io",
        "HelmRepository": "helmrepositories.source.toolkit.fluxcd.io",
        "HelmChart": "helmcharts.source.toolkit.fluxcd.io",
    ]

    /// A `sourceRef` (`kind`, `name`, `namespace` — the referrer's when
    /// none): nil without a name, or for a kind Flux's sources don't have.
    package static func source(_ reference: Any?, in namespace: String) -> FluxSource? {
        guard let reference = reference as? [String: Any], let kind = reference["kind"] as? String, let name = reference["name"] as? String,
            !name.isEmpty, let resource = sourceResources[kind]
        else { return nil }
        let place = (reference["namespace"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? namespace
        return FluxSource(kind: kind, resource: resource, name: name, namespace: place)
    }

    /// What `flux reconcile … --with-source` annotates first, in its order,
    /// as far as the object says — as flux finds it: a Kustomization's
    /// `spec.sourceRef`; a HelmRelease's `spec.chartRef` (an OCIRepository,
    /// or a HelmChart, whose own source is that chart's to say —
    /// `chartSources`), else the HelmChart its chart template makes
    /// (`<namespace>-<name>`, in the template's source's namespace) and
    /// that source. Nil when it names none flux could fetch.
    package static func sources(of object: [String: Any], resource: String) -> [FluxSource]? {
        let metadata = object["metadata"] as? [String: Any] ?? [:]
        let namespace = metadata["namespace"] as? String ?? ""
        let name = metadata["name"] as? String ?? ""
        let spec = object["spec"] as? [String: Any] ?? [:]
        switch resource {
        case "kustomizations.kustomize.toolkit.fluxcd.io":
            return source(spec["sourceRef"], in: namespace).map { [$0] }
        case "helmreleases.helm.toolkit.fluxcd.io":
            if spec["chartRef"] != nil {
                guard let chart = source(spec["chartRef"], in: namespace), ["OCIRepository", "HelmChart"].contains(chart.kind) else { return nil }
                return [chart]
            }
            let template = ((spec["chart"] as? [String: Any])?["spec"] as? [String: Any]) ?? [:]
            guard let origin = source(template["sourceRef"], in: namespace) else { return nil }
            let chart = FluxSource(kind: "HelmChart", resource: sourceResources["HelmChart"]!, name: "\(namespace)-\(name)", namespace: origin.namespace)
            return [chart, origin]
        default:
            return nil
        }
    }

    /// A HelmChart's own source, which flux fetches after annotating the
    /// chart (`spec.sourceRef`, in the chart's namespace).
    package static func chartSources(of chart: [String: Any], at namespace: String) -> [FluxSource] {
        source((chart["spec"] as? [String: Any])?["sourceRef"], in: namespace).map { [$0] } ?? []
    }

    /// `flux reconcile kustomization 'web' --with-source --context 'C' -n 'NS'`:
    /// its source fetched first, then it, flux waiting for each.
    package static func fluxReconcileLine(words: [String], name: String, namespace: String, context: String) -> String {
        let q = KubeCommands.quoted
        return (["flux", "reconcile"] + words + [q(name), "--with-source", "--context", q(context), "-n", q(namespace)]).joined(separator: " ")
    }
}
