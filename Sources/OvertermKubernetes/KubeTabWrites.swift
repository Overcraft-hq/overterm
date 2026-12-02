import Foundation

/// A write that runs as kubectl in a terminal tab rather than as a request
/// (stage 2a, part 3 — docs/design/kubernetes/analysis.md, Sections 2.4,
/// 2.9, 2.15 and 5): a drain, where evictions and what a
/// PodDisruptionBudget blocks show as they go; a rollback to a revision
/// picked from the ReplicaSets' history (`rollout undo` is kubectl's own
/// logic, not copied); a debug container in a pod; a shell on a node
/// (stage 3b), through a privileged pod kubectl debug makes there.
/// Each is a writing process (`KubeProcessVerb.writes`): refused on a
/// read-only context by the process class check, its access reviewed,
/// confirmed in the window naming the context and namespace — the name
/// typed where rule 4 says — then typed into a tab pinned to the context,
/// `--context` and `-n` always, quoted for zsh. Pure.
package enum KubeTabWrite: Equatable, Sendable {
    /// `kubectl drain NODE --ignore-daemonsets`: cordoned, then its pods
    /// evicted (DaemonSets' stay), each as its PodDisruptionBudgets allow.
    /// `namespace`: its tab's, for `-n` (rule 7: always; a node's drain
    /// reads none, and evicts across the cluster).
    case drain(node: String, namespace: String)
    /// `kubectl rollout undo deployment/NAME --to-revision=N`; `images`:
    /// that revision's, for the confirmation.
    case rolloutUndo(deployment: String, namespace: String, revision: Int, images: [String])
    /// `kubectl debug -it POD --image=I --target=C`: an ephemeral container
    /// beside C, sharing its processes, attached.
    case debug(pod: String, namespace: String, container: String?, image: String)
    /// A node shell: `kubectl debug node/NODE -it --profile=sysadmin
    /// --image=I … -- chroot /host sh -c '…'` — a privileged pod on the
    /// node, in its process, network and IPC namespaces, made in
    /// `namespace`, its shell rooted in the node's own filesystem (bash
    /// where the node has it, else sh). kubectl leaves the pod behind.
    case nodeShell(node: String, namespace: String, image: String)
    /// `argocd app sync APP --app-namespace NS --core --kube-context C`
    /// (stage 4): Argo CD's own sync — its hooks, waves and pruning are
    /// argocd's, never copied —, in core mode so it reaches the context's
    /// cluster, not whichever Argo CD server argocd is logged in to.
    /// `controlPlane`: Argo CD's own namespace, which core mode takes from
    /// the context's — the tab's pin (`KubeGitOps.argoNamespace`).
    case argoSync(app: String, namespace: String, controlPlane: String)
    /// `flux reconcile kustomization NAME --with-source`: its source
    /// fetched first, flux waiting for each; `words`, what flux calls the
    /// kind; `sources`, what flux annotates before it, read off the object
    /// (`KubeGitOps.sources`) — each reviewed too.
    case fluxReconcile(words: [String], resource: String, name: String, namespace: String, sources: [KubeGitOps.FluxSource])
    /// `argocd app rollback APP ID --app-namespace NS --core --kube-context C`
    /// (K8S-G3): what history entry `entry` deployed, synced again by
    /// argocd's own rollback — only with auto-sync off, which argocd asks.
    /// `controlPlane` as a sync's.
    case argoRollback(app: String, namespace: String, controlPlane: String, entry: KubeGitOps.ArgoHistoryEntry)

    package var verb: KubeProcessVerb {
        switch self {
        case .drain: .drain
        case .rolloutUndo: .rolloutUndo
        case .debug: .debug
        case .nodeShell: .nodeShell
        case .argoSync: .argoSync
        case .fluxReconcile: .fluxReconcile
        case .argoRollback: .argoRollback
        }
    }

    /// The object's own name — what rule 4 asks to be typed.
    package var name: String {
        switch self {
        case .drain(let node, _), .nodeShell(let node, _, _): node
        case .rolloutUndo(let deployment, _, _, _): deployment
        case .debug(let pod, _, _, _): pod
        case .argoSync(let app, _, _): app
        case .fluxReconcile(_, _, let name, _, _): name
        case .argoRollback(let app, _, _, _): app
        }
    }

    /// The image a debug container or a node shell runs: the confirmation's
    /// field, prefilled with the settings' (`KubernetesModel.debugImage`,
    /// `nodeShellImage`); nil for the others.
    package var image: String? {
        switch self {
        case .debug(_, _, _, let image), .nodeShell(_, _, let image): image
        default: nil
        }
    }

    /// The same write running `image` instead — what the field said; any
    /// other write is itself.
    package func with(image: String) -> KubeTabWrite {
        switch self {
        case .debug(let pod, let namespace, let container, _): .debug(pod: pod, namespace: namespace, container: container, image: image)
        case .nodeShell(let node, let namespace, _): .nodeShell(node: node, namespace: namespace, image: image)
        default: self
        }
    }

    /// The image the field's text names, trimmed and checked as the docker
    /// CLI reads a name (`DockerImageReference`) — no space, no leading `-`,
    /// so nothing but an image reaches `--image=`; else why not.
    package static func image(from text: String?) -> Result<String, KubeCommands.Refused> {
        let image = (text ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        guard !image.isEmpty else { return .failure(KubeCommands.Refused(reason: "No image was given: nothing was run.")) }
        guard DockerImageReference(image) != nil else {
            return .failure(KubeCommands.Refused(reason: "\(image) isn't an image reference (name[:tag][@digest]): nothing was run."))
        }
        return .success(image)
    }

    /// The namespace its command names (`-n`, always).
    package var namespace: String {
        switch self {
        case .drain(_, let namespace), .rolloutUndo(_, let namespace, _, _), .debug(_, let namespace, _, _), .nodeShell(_, let namespace, _),
            .argoSync(_, let namespace, _), .fluxReconcile(_, _, _, let namespace, _), .argoRollback(_, let namespace, _, _):
            namespace
        }
    }

    /// Where it acts, for the confirmation: nil across the cluster — a
    /// drain evicts in every namespace, whatever its `-n`.
    package var scopeNamespace: String? {
        if case .drain = self { return nil }
        return namespace
    }

    /// `node fake-node-1`, `deployment shop/web`, `pod shop/web-7d9`.
    package var spoken: String {
        switch self {
        case .drain(let node, _), .nodeShell(let node, _, _): "node \(node)"
        case .rolloutUndo(let deployment, let namespace, _, _): "deployment \(namespace)/\(deployment)"
        case .debug(let pod, let namespace, _, _): "pod \(namespace)/\(pod)"
        case .argoSync(let app, let namespace, _): "application \(namespace)/\(app)"
        case .fluxReconcile(let words, _, let name, let namespace, _): "\(words.last ?? "object") \(namespace)/\(name)"
        case .argoRollback(let app, let namespace, _, _): "application \(namespace)/\(app)"
        }
    }

    /// The words, unchecked (`KubeCommands.command(_:in:)` checks them first).
    package func line(context: String) -> String {
        let q = KubeCommands.quoted
        var words: [String]
        switch self {
        // Not kubectl's: each says its context its own way.
        case .argoSync(let app, let namespace, _): return KubeGitOps.argoSyncLine(app: app, namespace: namespace, context: context)
        case .fluxReconcile(let kind, _, let name, let namespace, _):
            return KubeGitOps.fluxReconcileLine(words: kind, name: name, namespace: namespace, context: context)
        case .argoRollback(let app, let namespace, _, let entry):
            return KubeGitOps.argoRollbackLine(app: app, id: entry.id, namespace: namespace, context: context)
        case .drain(let node, _):
            words = ["kubectl", "drain", q(node), "--ignore-daemonsets"]
        case .rolloutUndo(let deployment, _, let revision, _):
            words = ["kubectl", "rollout", "undo", q("deployment/" + deployment), "--to-revision=\(revision)"]
        case .debug(let pod, _, let container, let image):
            words = ["kubectl", "debug", "-it", q(pod), "--image=" + q(image)]
            if let container, !container.isEmpty { words.append("--target=" + q(container)) }
        case .nodeShell(let node, _, let image):
            words = ["kubectl", "debug", q("node/" + node), "-it", "--profile=sysadmin", "--image=" + q(image)]
        }
        words += ["--context", q(context), "-n", q(namespace)]
        // The command in the pod comes after --, last.
        if case .nodeShell = self { words += ["--", "chroot", "/host", "sh", "-c", q(KubeCommands.shellScript)] }
        return words.joined(separator: " ")
    }

    /// What the cluster's access review is asked first, and where (nil:
    /// across the cluster — a drain evicts in every namespace).
    package var accesses: [(access: KubeAccess, namespace: String?)] {
        switch self {
        case .drain:
            [(KubeAccess(verb: "patch", resource: "nodes"), nil), (KubeAccess(verb: "create", resource: "pods/eviction"), nil)]
        case .rolloutUndo(_, let namespace, _, _):
            [(KubeAccess(verb: "patch", resource: "deployments.apps"), namespace)]
        case .debug(_, let namespace, _, _):
            [(KubeAccess(verb: "patch", resource: "pods/ephemeralcontainers"), namespace), (KubeAccess.attach, namespace)]
        case .nodeShell(_, let namespace, _):
            [(KubeAccess(verb: "create", resource: "pods"), namespace), (KubeAccess.attach, namespace)]
        // argocd's core mode sets the Application's operation, reading Argo CD's settings and its
        // repositories' and clusters' secrets in its own namespace; flux annotates the object's
        // sources first, then the object.
        case .argoSync(_, let namespace, let controlPlane), .argoRollback(_, let namespace, let controlPlane, _):
            [(Self.argoPatch, namespace), (KubeAccess(verb: "get", resource: "configmaps"), controlPlane), (KubeAccess(verb: "list", resource: "secrets"), controlPlane)]
        case .fluxReconcile(_, let resource, _, let namespace, let sources):
            [(KubeAccess(verb: "patch", resource: resource), namespace)] + sources.map { (KubeAccess(verb: "patch", resource: $0.resource), $0.namespace) }
        }
    }

    package static let argoPatch = KubeAccess(verb: "patch", resource: "applications.argoproj.io")

    /// The same, for a verb before its object is read; `kind`, the object's.
    /// A sync's Argo CD namespace and a reconcile's sources are known only
    /// once it is read: what they add is asked then (`runTabWrite`).
    package static func accesses(_ verb: KubeProcessVerb, namespace: String?, kind: KubeResourceKind? = nil) -> [(access: KubeAccess, namespace: String?)] {
        switch verb {
        case .argoSync, .argoRollback: return [(argoPatch, namespace)]
        case .fluxReconcile:
            guard let kind else { return [] }
            return KubeTabWrite.fluxReconcile(words: [], resource: kind.fullName, name: "", namespace: namespace ?? "", sources: []).accesses
        default: break
        }
        return switch verb {
        case .drain: KubeTabWrite.drain(node: "", namespace: namespace ?? "").accesses
        case .rolloutUndo: KubeTabWrite.rolloutUndo(deployment: "", namespace: namespace ?? "", revision: 0, images: []).accesses
        case .debug: KubeTabWrite.debug(pod: "", namespace: namespace ?? "", container: nil, image: "").accesses
        case .nodeShell: KubeTabWrite.nodeShell(node: "", namespace: namespace ?? "", image: "").accesses
        default: []
        }
    }

    /// The tab verbs a kind has: a node's drain and debug, a Deployment's
    /// rollback, a pod's debug container (where the server serves
    /// ephemeral containers).
    package static func offered(_ verb: KubeProcessVerb, on kind: KubeResourceKind) -> Bool {
        let core = kind.group.isEmpty
        switch verb {
        case .drain, .nodeShell: return core && kind.resource == "nodes"
        case .rolloutUndo: return kind.group == "apps" && kind.resource == "deployments" && kind.verbs.contains("patch")
        case .debug: return core && kind.resource == "pods" && kind.subresources.contains("ephemeralcontainers")
        case .argoSync, .argoRollback: return KubeGitOps.isArgoApplication(kind) && kind.verbs.contains("patch")
        case .fluxReconcile: return KubeGitOps.flux(kind)?.withSource == true && kind.verbs.contains("patch")
        default: return false
        }
    }

    /// The verbs in a menu's order.
    package static let verbs: [KubeProcessVerb] = [.debug, .nodeShell, .rolloutUndo, .drain, .argoSync, .argoRollback, .fluxReconcile]

    package static func title(_ verb: KubeProcessVerb) -> String {
        switch verb {
        case .debug: "Debug Container in a Tab…"
        case .nodeShell: "Node Shell in a Tab…"
        case .rolloutUndo: "Roll Back in a Tab…"
        case .drain: "Drain in a Tab…"
        case .argoSync: "Sync in a Tab…"
        case .fluxReconcile: "Reconcile with Source in a Tab…"
        case .argoRollback: "Roll Back to History Entry in a Tab…"
        default: verb.title
        }
    }

    package static func label(_ verb: KubeProcessVerb) -> String {
        switch verb {
        case .debug: "Debug"
        case .nodeShell: "Node Shell"
        case .rolloutUndo: "Roll Back"
        case .drain: "Drain"
        case .argoSync: "Sync"
        case .fluxReconcile: "Reconcile with Source"
        case .argoRollback: "Roll Back"
        default: verb.title
        }
    }

    package static func symbol(_ verb: KubeProcessVerb) -> String {
        switch verb {
        case .debug: "ladybug"
        case .nodeShell: "terminal"
        case .rolloutUndo: "clock.arrow.circlepath"
        case .drain: "arrow.down.to.line"
        case .argoSync: "arrow.triangle.2.circlepath.circle"
        case .fluxReconcile: "arrow.triangle.2.circlepath"
        case .argoRollback: "clock.arrow.circlepath"
        default: "terminal"
        }
    }

    /// What the confirmation says (rule 3): the context and namespace —
    /// production in capitals —, what happens, the command the tab runs,
    /// and the name to type where `rule` asks it.
    package func confirmation(context: KubeContext, rule: KubeProcessRule) -> KubeWriteConfirmation {
        let command = line(context: context.name)
        let place =
            (context.isProduction ? KubeWriteConfirmation.productionMark : "") + context.name + " · "
            + (scopeNamespace.map { "namespace \($0)" } ?? "cluster-wide")
        let title: String
        let what: String
        let button: String
        switch self {
        case .drain(let node, _):
            title = "Drain node \(node)?"
            what =
                "It is cordoned, then its pods are evicted — DaemonSets' stay — each only as its PodDisruptionBudgets allow: "
                + "the tab shows what is evicted and what blocks it. Uncordon it after."
            button = "Drain in a Tab"
        case .rolloutUndo(let deployment, let namespace, let revision, let images):
            title = "Roll back deployment \(namespace)/\(deployment) to revision \(revision)?"
            what =
                "Its pod template goes back to revision \(revision)'s"
                + (images.isEmpty ? "" : " (" + images.joined(separator: ", ") + ")")
                + ", as kubectl rollout undo puts it back: a rollout then replaces its pods."
            button = "Roll Back in a Tab"
        case .debug(let pod, let namespace, let container, let image):
            title = "Add a debug container to pod \(namespace)/\(pod)?"
            what =
                "An ephemeral container running \(image) joins the pod"
                + (container.map { ", seeing container \($0)'s processes" } ?? "")
                + ", and the tab attaches to it. It stays in the pod's spec until the pod goes: it can't be removed."
            button = "Debug in a Tab"
        case .nodeShell(let node, let namespace, let image):
            title = "Open a shell on node \(node)?"
            what =
                "A privileged pod running \(image) is made on the node in namespace \(namespace) (kubectl debug's sysadmin profile: the node's "
                + "process, network and IPC namespaces), and the tab's shell runs as root in the node's own filesystem: what it does changes "
                + "the node. kubectl leaves the pod (node-debugger-\(node)-…) when the shell ends: delete it after."
            button = "Open Node Shell"
        case .argoSync(let app, let namespace, let controlPlane):
            title = "Sync application \(namespace)/\(app)?"
            what =
                "argocd applies what its source says now — pruning what it is set to prune, running its hooks — and the tab shows it as it goes. "
                + "In core mode it reaches \(context.displayName) by the context, not an Argo CD server it may be logged in to, "
                + "and reads Argo CD's settings in namespace \(controlPlane), the tab's."
            button = "Sync in a Tab"
        case .fluxReconcile(let words, _, let name, let namespace, let sources):
            title = "Reconcile \(words.last ?? "object") \(namespace)/\(name) with its source?"
            what =
                "flux fetches its source again"
                + (sources.isEmpty ? "" : " (" + sources.map(\.spoken).joined(separator: ", then ") + ")")
                + ", then reconciles it, and the tab shows each as flux waits for it."
            button = "Reconcile in a Tab"
        case .argoRollback(let app, let namespace, let controlPlane, let entry):
            title = "Roll back application \(namespace)/\(app) to history \(entry.spoken)?"
            what =
                "argocd syncs what that entry deployed again, as argocd app rollback does — its hooks run and what it prunes goes, as a sync's — "
                + "and the tab shows it as it goes. Auto-sync is off, so it stays there until the next sync. "
                + "In core mode it reaches \(context.displayName) by the context and reads Argo CD's settings in namespace \(controlPlane), the tab's."
            button = "Roll Back in a Tab"
        }
        var lines = [what, "Runs in a new tab pinned to \(context.displayName): \(command)"]
        if image != nil { lines.append("The image is the field's: another one typed there is checked, then asked again with its own line.") }
        let typed = rule.typedName ? name : nil
        if let typed { lines.append("Type \(typed) to confirm.") }
        return KubeWriteConfirmation(
            verb: nil, title: title, scope: place, detail: lines.joined(separator: "\n"), button: button, typedName: typed,
            production: context.isProduction, kubectl: command, image: image)
    }

    /// What the page says once its tab is open.
    package func opened(context: String) -> String {
        switch self {
        case .drain(let node, _): "Draining node \(node) in a new tab, in \(context)."
        case .rolloutUndo(let deployment, let namespace, let revision, _):
            "Rolling back deployment \(namespace)/\(deployment) to revision \(revision) in a new tab, in \(context)."
        case .debug(let pod, let namespace, _, _): "A debug container for pod \(namespace)/\(pod) in a new tab, in \(context)."
        case .nodeShell(let node, _, _): "A shell on node \(node) in a new tab, in \(context)."
        case .argoSync(let app, let namespace, _): "Syncing application \(namespace)/\(app) in a new tab, in \(context)."
        case .fluxReconcile(let words, _, let name, let namespace, _):
            "Reconciling \(words.last ?? "object") \(namespace)/\(name) with its source in a new tab, in \(context)."
        case .argoRollback(let app, let namespace, _, let entry):
            "Rolling back application \(namespace)/\(app) to history \(entry.spoken) in a new tab, in \(context)."
        }
    }
}

/// A write that runs as a command in a tab pinned to its context —
/// kubectl's (`KubeTabWrite`) or helm's (`KubeHelmWrite`) — as the page's
/// one path for them takes it (`confirmTabWrite`): its process verb for
/// the class check, the name rule 4 asks to be typed, its words, its
/// confirmation and what the page says once its tab is open.
package protocol KubeTabCommand: Sendable {
    var verb: KubeProcessVerb { get }
    var name: String { get }
    /// The image its confirmation's field holds; nil, no field.
    var image: String? { get }
    /// The same command with the image the field said.
    func with(image: String) -> Self
    /// Why it can't be built whatever the context: nil when it can.
    var refused: String? { get }
    func line(context: String) -> String
    func confirmation(context: KubeContext, rule: KubeProcessRule) -> KubeWriteConfirmation
    func opened(context: String) -> String
}

extension KubeTabCommand {
    package var refused: String? { nil }
    package var image: String? { nil }
    package func with(image: String) -> Self { self }
}

extension KubeTabWrite: KubeTabCommand {}

extension KubeCommands {
    /// The debug container's image when neither the context nor the setting names one.
    package static let defaultDebugImage = "busybox:1.36"

    /// A tab write's command, checked against the context first: nothing
    /// the process class check refuses is built.
    package static func command(_ write: some KubeTabCommand, in context: KubeContext) throws -> String {
        if let refused = KubeProcessCheck.rule(write.verb, for: context).refused { throw Refused(reason: refused) }
        if let refused = write.refused { throw Refused(reason: refused) }
        return write.line(context: context.name)
    }
}

/// One revision of a Deployment: a ReplicaSet it owns, by its
/// `deployment.kubernetes.io/revision`. Pure.
package struct KubeRevision: Equatable, Sendable {
    package var revision: Int
    package var name: String
    package var images: [String]
    package var created: Date?
    package var cause: String?
    package var current: Bool

    /// The Deployment's ReplicaSets as revisions, newest first: only those
    /// it owns (its uid, else its kind and name), the one it says it is at
    /// marked current.
    package static func of(_ sets: [[String: Any]], deployment: [String: Any]) -> [KubeRevision] {
        let metadata = KubeAgentText.map(deployment["metadata"])
        let uid = metadata["uid"] as? String
        let name = metadata["name"] as? String ?? ""
        let at = KubeAgentText.string(KubeAgentText.map(metadata["annotations"])["deployment.kubernetes.io/revision"]).flatMap { Int($0) }
        let owned = sets.filter { KubeMCPText.isOwned($0, by: uid, name: name, kind: "Deployment") }
        let revisions = owned.compactMap { set -> KubeRevision? in
            guard let revision = KubeAgentText.revision(set) else { return nil }
            let setMetadata = KubeAgentText.map(set["metadata"])
            let template = KubeAgentText.map(KubeAgentText.map(set["spec"])["template"])
            let images = KubeAgentText.list(KubeAgentText.map(template["spec"])["containers"]).compactMap { $0["image"] as? String }
            return KubeRevision(
                revision: revision, name: KubeAgentText.name(set), images: images,
                created: (setMetadata["creationTimestamp"] as? String).flatMap(KubeTime.date),
                cause: KubeAgentText.string(KubeAgentText.map(setMetadata["annotations"])["kubernetes.io/change-cause"]), current: false)
        }.sorted { $0.revision > $1.revision }
        let current = at ?? revisions.first?.revision
        return revisions.map {
            var revision = $0; revision.current = revision.revision == current; return revision
        }
    }

    /// What a rollback may go to: every revision but the current one,
    /// newest first, at most `limit` (a sheet's buttons).
    package static func choices(_ revisions: [KubeRevision], limit: Int = 8) -> [KubeRevision] {
        Array(revisions.filter { !$0.current }.prefix(limit))
    }

    /// `Revision 1 — nginx:1.26 · 3h ago`.
    package func label(now: Date) -> String {
        var text = "Revision \(revision)"
        if !images.isEmpty { text += " — " + images.joined(separator: ", ") }
        if let created { text += " · \(KubeAge.format(max(0, now.timeIntervalSince(created)))) ago" }
        return text
    }
}
