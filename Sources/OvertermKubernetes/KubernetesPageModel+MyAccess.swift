import Foundation

// MARK: My Access (K8S-G7)

extension KubernetesModel {
    /// A namespace's rules for `context`: a SelfSubjectRulesReview through
    /// its writable socket, or — a read-only one's takes no POST —
    /// `kubectl auth can-i --list` under the proxies' credential rules. A
    /// test's or a scenario's `rulesOverride` stands in.
    package func accessRules(_ context: KubeContext, namespace: String) async -> KubeRulesAnswer {
        if let rulesOverride { return await rulesOverride(context, namespace) }
        if context.isWritable {
            guard let client = client(for: context.name) else { return .failed("Kubernetes is off, or the context is gone.") }
            return await client.rulesReview(namespace: namespace)
        }
        return await KubeCanIRunner.list(context, namespace: namespace, configuration: proxyConfiguration, proxies: proxies)
    }
}

/// My Access, over the page (`KubeMyAccessView`): from the context card
/// and the sidebar context row's menu, and ⌘K. What the user may do kind
/// by kind in the namespaces shown, and who holds which role — read
/// while it shows, dropped when it closes.
extension KubernetesPageModel {
    /// The window for `context` (nil: the one selected).
    package func openMyAccess(_ context: KubeContext? = nil) {
        guard let context = context ?? model.selected else { return }
        myAccess?.cancel()
        cheatSheet = false
        picker = nil
        command = nil
        contextSettingsDraft = nil
        let model = self.model
        let session = KubeMyAccessSession(
            context: context, scope: context.name == model.selected?.name ? model.scope : .all, catalog: model.catalog,
            client: model.client(for: context.name)
        ) { [weak model] namespace in
            guard let model else { return .failed("Kubernetes is off.") }
            return await model.accessRules(context, namespace: namespace)
        }
        myAccess = session
        session.load()
    }

    package func closeMyAccess() {
        myAccess?.cancel()
        myAccess = nil
        giveListTheKeyboard()
    }
}
