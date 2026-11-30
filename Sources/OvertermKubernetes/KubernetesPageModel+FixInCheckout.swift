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
        commandProblem = nil
        guard fixingInCheckout == nil, let binding = fixInCheckoutBinding(finding), let context = model.selectedName else { return }
        guard let client = model.client(for: context) else {
            commandProblem = "Kubernetes is off, or \(context) is no longer in the kubeconfig."
            return
        }
        guard let discovery = model.knownDiscovery(of: context), let ref = finding.subject.link.resolve(in: discovery, context: context) else {
            commandProblem = "\(finding.subject.kind) isn't served by \(context)."
            return
        }
        let known = model.contexts.context(named: context)
        let briefContext = KubeBriefContext(name: context, production: known?.isProduction ?? true, writable: known?.isWritable ?? false)
        let root = URL(fileURLWithPath: binding.checkout)
        let checkoutName = root.lastPathComponent
        let git = KubeGitOpsCheckouts.shared.git
        fixingInCheckout = finding.id
        Task { [weak self] in
            let manifests = await KubeCheckoutManifests.read(root, git: git)
            let paths = KubeFixInCheckout.files(for: finding.subject, in: manifests, boundNamespace: binding.namespace)
            guard !paths.isEmpty else {
                self?.fixingInCheckout = nil
                self?.commandProblem = KubeFixInCheckout.notFound(finding.subject, checkout: checkoutName, read: manifests)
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
            let scrub = KubeAgentBriefing.scrubber(env: [], names: Set([finding.subject.name] + [finding.subject.namespace].compactMap { $0 }))
            var brief = KubeFixInCheckout.brief(
                finding, context: briefContext, checkout: binding.checkout, checkoutName: checkoutName, files: files,
                moreFiles: max(0, paths.count - KubeFixInCheckout.maxFiles), object: shown, scrub: scrub)
            if let note { brief.text += "\n" + note }
            guard let self else { return }
            self.fixingInCheckout = nil
            self.actions?.askWhy(brief)
        }
    }
}
