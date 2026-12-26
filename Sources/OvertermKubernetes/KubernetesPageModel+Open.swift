import Foundation

// MARK: What opens through a forward (stage 1d; docs/design/kubernetes/analysis.md, 3.8)

extension KubernetesPageModel {
    // MARK: An Ingress: `o`, in the default browser

    /// The Ingress `o` opens: the detail's while it shows one, else the
    /// list's one selected row.
    package var ingressRef: KubeObjectRef? {
        if let detail { return detail.ref.isIngress ? detail.ref : nil }
        guard selection.count == 1, let row = rows.first(where: { selection.contains($0.id) }), let ref = ref(for: row.id), ref.isIngress else {
            return nil
        }
        return ref
    }

    package func ingressVerb(for ref: KubeObjectRef) -> ResourceVerb? {
        guard ref.isIngress else { return nil }
        return ResourceVerb(title: "Open in Browser", label: "Open", symbol: "safari", place: .button, key: KubernetesKey.openForward.key, group: 5) {
            [weak self] in self?.openIngress(ref)
        }
    }

    /// Where the Ingress is reached — its hosts, https where its TLS names
    /// them, else its address — in the default browser: the detail's
    /// object, else one GET. Several hosts: which one is asked.
    package func openIngress(_ ref: KubeObjectRef) {
        commandProblem = nil
        if let detail, detail.ref == ref, let json = detail.object?.json { return openIngress(ref, KubeIngressLinks.urls(of: json)) }
        guard let client = model.client(for: ref.context) else {
            commandProblem = "Kubernetes is off, or \(ref.context) is no longer in the kubeconfig."
            return
        }
        Task { [weak self] in
            let urls: [URL]
            do {
                urls = KubeIngressLinks.urls(of: try await client.object(ref.kind, namespace: ref.namespace, name: ref.name).json)
            } catch {
                self?.commandProblem = "Couldn't read ing/\(ref.name): \(KubernetesModel.said(error))"
                return
            }
            self?.openIngress(ref, urls)
        }
    }

    private func openIngress(_ ref: KubeObjectRef, _ urls: [URL]) {
        guard let first = urls.first else {
            commandProblem = "ing/\(ref.name) has no host or address yet."
            return
        }
        guard urls.count > 1 else {
            actions?.openExternal(first)
            return
        }
        let shown = Array(urls.prefix(8))
        actions?.choose(
            "Open which host of ing/\(ref.name)?", "In your browser: the cluster's own front door, not a forward.", shown.map(\.absoluteString)
        ) { [weak self] index in
            guard shown.indices.contains(index) else { return }
            self?.actions?.openExternal(shown[index])
        }
    }

    // MARK: A database: `d`, in the Database client

    /// What `d` acts on: the detail's pod, Deployment, StatefulSet or
    /// Service, else the list's one selected of them.
    package var databaseRef: KubeObjectRef? {
        if let detail { return Self.mayRunDatabase(detail.ref) ? detail.ref : nil }
        guard selection.count == 1, let row = rows.first(where: { selection.contains($0.id) }), let ref = ref(for: row.id), Self.mayRunDatabase(ref) else {
            return nil
        }
        return ref
    }

    package static func mayRunDatabase(_ ref: KubeObjectRef) -> Bool {
        ref.namespace != nil && ["pods", "deployments.apps", "statefulsets.apps", "services"].contains(ref.kind.fullName)
    }

    /// `pod db-0`, `sts/db`: an object as `d`'s words name it.
    private static func said(_ ref: KubeObjectRef) -> String {
        switch ref.kind.fullName {
        case "deployments.apps": "deploy/\(ref.name)"
        case "statefulsets.apps": "sts/\(ref.name)"
        case "services": "svc/\(ref.name)"
        default: "pod \(ref.name)"
        }
    }

    /// Open in Database Client, on a pod or a workload whose detail read
    /// it runs a database the client speaks, and on a Service with a port
    /// one of those listens on — greyed with why while a forward can't
    /// start (`kubectl auth can-i create pods/portforward`).
    package func databaseVerb(for ref: KubeObjectRef) -> ResourceVerb? {
        guard Self.mayRunDatabase(ref), let detail, detail.ref == ref, let json = detail.object?.json,
            let context = model.contexts.context(named: ref.context), let namespace = ref.namespace
        else { return nil }
        let title: String
        if ref.kind.fullName == "services" {
            guard let kind = KubeDatabase.likely(service: json) else { return nil }
            title = kind.title
        } else {
            guard let target = KubeDatabase.detect(KubeDatabase.podLike(json)) else { return nil }
            title = target.kind.title
        }
        return ResourceVerb(
            title: "Open in Database Client", label: title, symbol: "cylinder.split.1x2", place: .button, key: KubernetesKey.database.key,
            unavailable: unavailable(.portForward, context, namespace), group: 5
        ) { [weak self] in self?.openInDatabase(ref) }
    }

    /// `d`: on `databaseRef`; false when there is none.
    @discardableResult
    package func openInDatabase() -> Bool {
        guard let ref = databaseRef else { return false }
        openInDatabase(ref)
        return true
    }

    /// The object read (the detail's, else one GET) and its database found
    /// by its image (`DockerClient`'s table) — a workload's in its
    /// template, a Service's in one of its ready pods. What its env takes
    /// from a Secret is asked about first — Cancel, and nothing starts.
    /// Then a forward to that port — one already running reused, else one
    /// started, after `kubectl auth can-i create pods/portforward` — and,
    /// once it forwards, the Secret read if the user said so (one GET of
    /// it, only the keys named kept, handed to the form, the rest dropped
    /// at once) and the Database client's form filled in: 127.0.0.1 and the
    /// forward's local port, the user and database its env writes, and what
    /// it is of (`DatabaseOrigin`) — a Deployment's pod is its Deployment's,
    /// so the next one is found when that pod is gone. A password written
    /// in the spec, or one not read, is left to type. Nothing is saved or
    /// connected here: the form does that, and keeps a password in the
    /// keychain only.
    package func openInDatabase(_ ref: KubeObjectRef) {
        commandProblem = nil
        guard Self.mayRunDatabase(ref), let (context, namespace) = reachable(ref) else { return }
        guard let client = model.client(for: ref.context) else {
            commandProblem = "Kubernetes is off, or \(ref.context) is no longer in the kubeconfig."
            return
        }
        let known = detail?.ref == ref ? detail?.object?.json : nil
        let what = Self.said(ref)
        Task { [weak self] in
            let place: KubeDatabasePlace
            do {
                let object: [String: Any]
                if let known { object = known } else { object = try await client.object(ref.kind, namespace: namespace, name: ref.name).json }
                place = try await KubeDatabasePlace.find(ref, object, namespace: namespace, client: client)
            } catch let refusal as DatabaseOriginRefusal {
                self?.commandProblem = refusal.words
                return
            } catch {
                self?.commandProblem = "Couldn't read \(ref.isPod ? "pod \(namespace)/\(ref.name)" : what): \(KubernetesModel.said(error))"
                return
            }
            guard let self else { return }
            guard let target = KubeDatabase.detect(place.pod) else {
                self.commandProblem =
                    KubeDatabase.otherClient(place.pod).map {
                        "\(what) runs \($0.rawValue), which the Database client doesn't speak (\(KubeDatabase.spoken)) — "
                            + "\(KubernetesKey.shell.key) opens a shell in \(ref.isPod ? "it" : "its pod"), where \($0.program) runs."
                    } ?? "\(what) runs no database the Database client speaks (\(KubeDatabase.spoken))."
                return
            }
            guard let end = place.end(for: target, context: context.name, namespace: namespace) else {
                self.commandProblem = "\(what) has no port that goes to \(target.kind.title)'s \(target.port) in its pods."
                return
            }
            let answer = await self.model.access.answer(context, namespace: namespace, .portForward)
            if let why = KubeAccessState.answered(answer).unavailable(.portForward, namespace: namespace) {
                self.commandProblem = why
                return
            }
            // Asked before anything starts: a Cancel leaves no forward behind.
            self.askForSecrets(target, context: context, namespace: namespace, of: ref.isPod ? "pod \(namespace)/\(ref.name)" : what) { [weak self] reads in
                Task { [weak self] in
                    guard let self else { return }
                    let local: Int
                    do {
                        local = try await KubeDatabaseForward.up(
                            end, context: context, forwards: self.forwards, preferred: target.port, pod: place.podName, tab: self.actions?.currentTab(),
                            isPortBound: self.isPortBound)
                    } catch {
                        self.commandProblem = error.localizedDescription
                        return
                    }
                    let read = reads ? await self.readSecrets(target, namespace: namespace, client: client) : KubeSecretValues()
                    var guess = KubeDatabase.connection(
                        target, pod: place.name, context: context.name, namespace: namespace, localPort: local, read: read)
                    guess.connection.origin = DatabaseOrigin(
                        .pod(
                            DatabaseOrigin.Pod(
                                context: context.name, namespace: namespace, owner: place.owner, name: place.ownerName,
                                pod: place.owner == .statefulset ? place.podName : nil, port: end.port)))
                    self.actions?.openDatabase(guess)
                }
            }
        }
    }

    /// Whether what the pod's env takes from Secrets is read: asked every
    /// time, naming the Secrets and keys, on production in its band's
    /// words; `then(true)` to read, `then(false)` to type — and on Cancel,
    /// nothing. Nothing wanted: `then(false)` at once.
    private func askForSecrets(
        _ target: KubeDatabaseTarget, context: KubeContext, namespace: String, of what: String, then: @escaping @MainActor (Bool) -> Void
    ) {
        let wanted = target.secretKeys
        guard !wanted.isEmpty else { return then(false) }
        let named = wanted.map(\.said).joined(separator: ", ")
        let field = target.passwordInSecret ? "Its password" : "Its user or database"
        let detail =
            (context.isProduction ? "PRODUCTION · \(context.name) · namespace \(namespace)\n" : "")
            + "\(field) comes from Secret \(named), as \(what)'s env says. Reading it is one GET of the Secret, which "
            + "returns every value it holds: only those keys are kept and handed to the connection form — a password saved with the connection "
            + "goes to the keychain, nowhere else. Not read, you type it in the form."
        actions?.choose(
            target.passwordInSecret ? "Read the database's password from its Secret?" : "Read the database's user from its Secret?", detail,
            ["Read from the Secret", "I'll Type It"]
        ) { index in then(index == 0) }
    }

    /// The Secrets the user agreed to read: one GET each, only the keys
    /// named kept (by `secret/key`), never logged or written; one that
    /// can't be read is said, and its keys left to type.
    private func readSecrets(_ target: KubeDatabaseTarget, namespace: String, client: KubeClient) async -> KubeSecretValues {
        var read = KubeSecretValues()
        for want in target.secretKeys {
            do {
                let answer = try await client.secret(.secrets, namespace: namespace, name: want.secret)
                read.read.insert(want.secret)
                for (key, value) in KubeDatabase.take(answer, keys: want.all) { read.values["\(want.secret)/\(key)"] = value }
            } catch {
                commandProblem = "Couldn't read Secret \(namespace)/\(want.secret): \(KubernetesModel.said(error)) — the form is left for you to fill in."
            }
        }
        return read
    }

    // MARK: A forward's API: the API client

    /// A forward's server's OpenAPI document, into the API client — on a press.
    package func importForwardAPI(_ id: UUID) {
        guard let source = forwards.openAPI[id] else { return }
        actions?.importAPI(source)
    }

    /// The palette's New Port-forward…: the sheet on the object `f` would
    /// act on; with none, the Services list, saying what to pick.
    package func newForward() {
        if portForward() { return }
        if let services = model.catalog.kind(fullName: KubeResourceKind.services.fullName) { showKind(services) }
        commandProblem = "Pick a pod, a Service or a Deployment, then \(KubernetesKey.portForward.key)."
    }

    // MARK: The palette

    /// The palette's forwards: New Port-forward…, then each forward — ↩
    /// opens it as `o` does (the browser column), or shows it on the page
    /// while it doesn't forward — its Stop while it runs, and the API its
    /// server publishes, to import. `show` brings the page up.
    package func forwardPaletteItems(show: @escaping @MainActor () -> Void) -> [PaletteItem] {
        var items = [
            PaletteItem(
                id: "a.kubernetes.forward.new", group: .action, title: "Kubernetes: New Port-forward…",
                subtitle: "On the selected pod, Service or Deployment  \(KubernetesKey.portForward.key)", symbol: "plus"
            ) { [weak self] _, _ in
                show()
                self?.newForward()
            }
        ]
        for forward in forwards.forwards {
            let spec = forward.spec
            let summary = "\(spec.hostPort) → \(spec.target)"
            items.append(
                PaletteItem(
                    id: "k.f.\(forward.id)", group: .kubernetes, title: "Forward \(summary)",
                    subtitle: ([forward.pod.map { "pod \($0)" }, spec.context, spec.namespace, forward.state.text].compactMap { $0 }).joined(separator: " · "),
                    symbol: "arrow.left.arrow.right"
                ) { [weak self] _, _ in
                    guard let self else { return }
                    if forward.isForwarding {
                        self.openForward(forward.id)
                    } else {
                        show()
                        self.showForwards()
                    }
                })
            guard !forward.state.isStopped else { continue }
            items.append(
                PaletteItem(
                    id: "k.fs.\(forward.id)", group: .kubernetes, title: "Stop Forward \(summary)",
                    subtitle: "Ends its kubectl port-forward · \(spec.context) · \(spec.namespace)", symbol: "stop.circle"
                ) { [weak self] _, _ in self?.stopForward(forward.id) })
            if let source = forwards.openAPI[forward.id] {
                items.append(
                    PaletteItem(
                        id: "k.fa.\(forward.id)", group: .kubernetes, title: "Import \(source.title) into the API Client",
                        subtitle: "The OpenAPI document \(summary) serves, as a Bruno collection in the checkout",
                        symbol: "antenna.radiowaves.left.and.right"
                    ) { [weak self] _, _ in self?.importForwardAPI(forward.id) })
            }
        }
        return items
    }
}
