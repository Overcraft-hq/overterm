import Foundation

// MARK: Fix in Checkout (K8S-N3)

extension KubernetesPageModel {
    /// The checkout bound where `finding`'s object lives: the selected
    /// tab's, else another's.
    package func fixInCheckoutBinding(_ finding: KubeHealth.Finding) -> KubeBinding? {
        guard KubeFixInCheckout.offers(finding), let context = model.selectedName, let namespace = finding.subject.namespace else { return nil }
        return KubeBindingStore.shared.binding(on: context, namespace: namespace, preferring: actions?.selectedBinding())
    }

    /// Fix in Checkout…: the bound checkout's committed manifests read (its
    /// git, bounded), the files naming the object found, the object read
    /// once (masked) and the files as committed — then the brief in the Ask
    /// Agent sheet, shown whole before anything is sent, for the checkout's
    /// agent. Nothing is written, to the cluster or the checkout.
    package func fixInCheckout(_ finding: KubeHealth.Finding) {
        guard fixingInCheckout == nil, let binding = fixInCheckoutBinding(finding), let context = model.selectedName else { return }
        handToCheckout(finding.subject, context: context, binding: binding, busy: finding.id) { briefContext, files, more, shown, scrub in
            KubeFixInCheckout.brief(
                finding, context: briefContext, checkout: binding.checkout, checkoutName: URL(fileURLWithPath: binding.checkout).lastPathComponent, files: files,
                moreFiles: more, object: shown, scrub: scrub)
        }
    }

    /// What Fix in Checkout and Sizing's Write to Checkout share: the bound
    /// checkout's committed manifests read (its git, bounded), the files
    /// naming `subject` found, the object read once (masked) and the files
    /// as committed — then `brief`'s in the Ask Agent sheet, shown whole
    /// before anything is sent. `busy` is what `fixingInCheckout` holds
    /// meanwhile. Nothing is written, to the cluster or the checkout.
    package func handToCheckout(
        _ subject: KubeHealth.Subject, context: String, binding: KubeBinding, busy: String,
        brief:
            @escaping @MainActor (KubeBriefContext, [(path: String, text: String?)], Int, (title: String, text: String)?, @escaping (String) -> String) ->
            KubeAgentBrief
    ) {
        commandProblem = nil
        guard fixingInCheckout == nil else { return }
        guard let client = model.client(for: context) else {
            commandProblem = "Kubernetes is off, or \(context) is no longer in the kubeconfig."
            return
        }
        guard let discovery = model.knownDiscovery(of: context), let ref = subject.link.resolve(in: discovery, context: context) else {
            commandProblem = "\(subject.kind) isn't served by \(context)."
            return
        }
        let known = model.contexts.context(named: context)
        let briefContext = KubeBriefContext(name: context, production: known?.isProduction ?? true, writable: known?.isWritable ?? false)
        let root = URL(fileURLWithPath: binding.checkout)
        let checkoutName = root.lastPathComponent
        let git = KubeGitOpsCheckouts.shared.git
        fixingInCheckout = busy
        Task { [weak self] in
            let manifests = await KubeCheckoutManifests.read(root, git: git)
            let paths = KubeFixInCheckout.files(for: subject, in: manifests, boundNamespace: binding.namespace)
            guard !paths.isEmpty else {
                self?.fixingInCheckout = nil
                self?.commandProblem = KubeFixInCheckout.notFound(subject, checkout: checkoutName, read: manifests)
                return
            }
            var files: [(path: String, text: String?)] = []
            for path in paths.prefix(KubeFixInCheckout.maxFiles) {
                var text: String?
                if let argument = KubeFixInCheckout.showArgument(path), let shown = try? await git(["show", argument], root, [0]) {
                    text = KubeFixInCheckout.fileText(shown)
                }
                files.append((path, text))
            }
            var shown: (title: String, text: String)?
            var note: String?
            do {
                let object = try await KubeAgentBriefing.within { try await client.object(ref.kind, namespace: ref.namespace, name: ref.name) }
                shown = KubeFixInCheckout.shown(object.json)
            } catch {
                note = "Not in this brief, couldn't be read: the object as the cluster has it (\(KubeAgentBriefing.said(error)))."
            }
            let scrub = KubeAgentBriefing.scrubber(env: [], names: Set([subject.name] + [subject.namespace].compactMap { $0 }))
            var made = brief(briefContext, files, max(0, paths.count - KubeFixInCheckout.maxFiles), shown, scrub)
            if let note { made.text += "\n" + note }
            guard let self else { return }
            self.fixingInCheckout = nil
            self.actions?.askWhy(made)
        }
    }
}
