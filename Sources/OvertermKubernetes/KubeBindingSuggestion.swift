import Foundation

// MARK: Where the page points with no binding, and the binding it suggests (pure)

/// Where the Kubernetes page points while a checkout is unbound: the
/// context the page has selected, else kubeconfig's current one — the
/// context the rail's Warnings already read. Made from the kubeconfig the
/// panel already reads; nothing more is asked.
package struct KubePagePoint: Equatable, Sendable {
    package enum Source: Equatable, Sendable {
        /// kubeconfig's current context (the page on it, or on none yet).
        case current
        /// One the page was switched to, not kubeconfig's current one.
        case page
        /// kubeconfig names no current context: the first it lists.
        case first
    }

    package var context: String
    package var production: Bool
    package var source: Source
    /// The context's own namespace (`namespace:` in kubeconfig), if it names one.
    package var namespace: String?

    package init(context: String, production: Bool, source: Source, namespace: String? = nil) {
        self.context = context
        self.production = production
        self.source = source
        self.namespace = namespace
    }

    /// The context as the panel names it: `fake-prod (production)`.
    package var named: String { context + (production ? " (production)" : "") }

    /// The panel's first line while unbound.
    package var said: String {
        switch source {
        case .current: "Not bound — the Kubernetes page follows kubeconfig's current context, \(named)."
        case .page: "Not bound — the Kubernetes page is on \(named), not kubeconfig's current context."
        case .first: "Not bound — kubeconfig names no current context; the Kubernetes page opens on \(named)."
        }
    }

    /// Whose warnings the rail shows: the Warnings section's label.
    package var whose: String {
        switch source {
        case .current: "current context"
        case .page, .first: "the page's context"
        }
    }
}

/// The one-press binding the unbound panel offers when the answer is
/// plain: the context the page points at, and the namespace the files name
/// when they name exactly one — else the context's own —, never one the
/// context is known not to have. When there is no plain answer, why, in
/// one line; "Choose Another…" (the form) is always there.
package enum KubeBindingSuggestion: Equatable, Sendable {
    case bind(context: String, namespace: String, production: Bool)
    case unsuggested(String)

    /// - Parameters:
    ///   - files: the distinct namespaces the checkout's files name
    ///     (`KubeBindingGuess.namespaces`).
    ///   - known: the context's namespaces as the page already listed them;
    ///     nil when they aren't known (not listed, refused, another context).
    package static func of(_ point: KubePagePoint, files: [String], known: [String]?) -> KubeBindingSuggestion {
        if files.count > 1 {
            let shown = files.prefix(3).joined(separator: ", ") + (files.count > 3 ? "…" : "")
            return .unsuggested("The files name \(files.count) namespaces (\(shown)): choose one.")
        }
        let fromFiles = files.first
        guard let namespace = fromFiles ?? point.namespace else {
            return .unsuggested("Neither the files nor \(point.context) name a namespace: choose one.")
        }
        if let known, !known.isEmpty, !known.contains(namespace) {
            let whose = fromFiles != nil ? "The files' namespace" : "The context's namespace"
            return .unsuggested("\(whose) \(namespace) isn't on \(point.context): choose one.")
        }
        return .bind(context: point.context, namespace: namespace, production: point.production)
    }

    /// The button's words: `Bind to fake-dev · shop`.
    package var label: String? {
        guard case .bind(let context, let namespace, _) = self else { return nil }
        return "Bind to \(context) · \(namespace)"
    }
}
