import Foundation

// MARK: The detail's keys (K8S-U1)

/// The detail's tabs and the verbs that had only a button or a menu item:
/// `i` YAML and `v` Events (the detail's, else the selected row's opened on
/// it), `{` and `}` the tab before and after, `C` Compare with…, `F` Quick
/// Forward, `D` Drain — each by the path its button takes, its guards with it.
extension KubernetesPageModel {
    /// The one object a key acts on: the detail's while it shows one, else
    /// the list's one selected row.
    package var keyTarget: KubeObjectRef? {
        if let detail { return detail.ref }
        guard selection.count == 1, let id = selection.first, rows.contains(where: { $0.id == id }) else { return nil }
        return ref(for: id)
    }

    /// `i` and `v`: the detail on `tab` — the one showing, unless another
    /// row is selected; else the selected row's detail opened on it.
    @discardableResult
    package func openDetailTab(_ tab: KubeDetailTab) -> Bool {
        if let detail, selection.isEmpty || ref(for: selection.first ?? "") == detail.ref {
            guard KubeDetailTab.tabs(for: detail.ref).contains(tab) else { return false }
            showTab(tab)
            return true
        }
        guard let row = rows.first(where: { selection.contains($0.id) }), let ref = ref(for: row.id), KubeDetailTab.tabs(for: ref).contains(tab) else {
            return false
        }
        detailTab = tab
        open(ref, from: .list)
        showTab(tab)
        return true
    }

    /// `}` and `{`: the detail's tab after or before the one showing, round
    /// the end; nothing without a detail.
    @discardableResult
    package func stepDetailTab(_ by: Int) -> Bool {
        guard let detail, let next = KubeDetailTab.step(from: detailTab, by: by, in: KubeDetailTab.tabs(for: detail.ref)) else { return false }
        showTab(next)
        return true
    }

    /// `C`: Compare with… on `keyTarget` — or why not, said.
    @discardableResult
    package func compareKey() -> Bool {
        guard let ref = keyTarget else { return false }
        let verb = compareVerb(for: ref)
        if let why = verb.unavailable {
            commandProblem = why
            return true
        }
        openCompare(ref)
        return true
    }

    /// `F`: Quick Forward on `forwardRef` (a pod, a Service, a Deployment).
    /// Its own checks — the port, `kubectl auth can-i` — say why it doesn't.
    @discardableResult
    package func quickForwardKey() -> Bool {
        guard let ref = forwardRef else { return false }
        quickForward(ref)
        return true
    }

    /// `D`: Drain on a node, by the one path every tab write takes (its
    /// class check, its access review, asked first).
    @discardableResult
    package func drainKey() -> Bool {
        guard let ref = writeTarget, KubeTabWrite.offered(.drain, on: ref.kind) else { return false }
        runTabWrite(.drain, on: ref)
        return true
    }
}

extension KubeDetailTab {
    /// The page's key for this tab, as its button's tooltip says it; nil
    /// for a tab reached by `{` and `}` only.
    package var key: String? {
        switch self {
        case .logs: KubernetesKey.logs.key
        case .yaml: KubernetesKey.yaml.key
        case .events: KubernetesKey.events.key
        case .history: KubernetesKey.history.key
        case .metrics: KubernetesKey.metrics.key
        case .overview, .runs, .network, .files: nil
        }
    }

    /// The tab `by` steps from `tab` in `tabs`, round the end; the first
    /// (or last) when `tab` isn't one of them. Pure.
    package static func step(from tab: KubeDetailTab, by: Int, in tabs: [KubeDetailTab]) -> KubeDetailTab? {
        guard !tabs.isEmpty else { return nil }
        guard let index = tabs.firstIndex(of: tab) else { return by >= 0 ? tabs.first : tabs.last }
        let count = tabs.count
        return tabs[((index + by) % count + count) % count]
    }
}
