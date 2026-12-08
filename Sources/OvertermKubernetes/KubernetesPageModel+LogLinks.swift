import Foundation

// MARK: A pod's log lines → the bound checkout's files (FLOW-G9)

extension KubernetesPageModel {
    /// Where a pod's log's `file:line`s are looked for: the checkout bound
    /// to the page's context and `namespace` (the selected tab's first).
    /// A pod's own folders are the cluster's, never this Mac's: no mounts.
    package func logLinks(namespace: String) -> LogLinkPlace? {
        guard let context = model.selectedName,
            let binding = KubeBindingStore.shared.binding(on: context, namespace: namespace, preferring: actions?.selectedBinding())
        else { return nil }
        return LogLinkPlace(checkout: binding.checkout)
    }
}
