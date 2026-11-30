import AppKit
import Combine

// MARK: Attention marks (docs/design/kubernetes/analysis.md, 3.13)

extension TerminalWindowController {
    /// The window's tabs' checkouts told to the attention watches (which
    /// follow only those with a tab open); their marks put on the bound
    /// checkout's tab, and "not watched" said where its failures can't mark it.
    package func wireKubernetesAttention() {
        let attention = KubeAttentionWatches.shared
        store.$tabs
            .combineLatest(store.$selectedID, diff.$root)
            .sink { [weak self] _, _, _ in
                // @Published fires before the value lands: looked at once it has.
                DispatchQueue.main.async { self?.reportKubernetesCheckouts() }
            }
            .store(in: &cancellables)
        attention.events
            .sink { [weak self] event in self?.applyKubernetesAttention(event) }
            .store(in: &cancellables)
        attention.$states
            .sink { [weak self] states in DispatchQueue.main.async { self?.updateKubernetesNotWatched(states) } }
            .store(in: &cancellables)
        // A follow begins in the key window's selected tab, and marks it when it ends (K8S-N1).
        KubeFollows.shared.originTab = { (NSApp.keyWindow?.windowController as? TerminalWindowController)?.store.selected?.id }
        KubeFollows.shared.ends
            .sink { [weak self] follow, end in self?.kubernetesFollowEnded(follow, end) }
            .store(in: &cancellables)
    }

    /// A follow settled: the tab it began in marked — done, or failed with
    /// Ask Why on the mark where there is something to ask about. A tab
    /// closed since, or none, the key window's selected one.
    package func kubernetesFollowEnded(_ follow: KubeFollow, _ end: KubeFollowEnd) {
        let own = follow.origin.flatMap { id in store.tabs.first { $0.id == id } }
        let ownedElsewhere = follow.origin != nil && own == nil && Self.windowHolding(tab: follow.origin) != nil
        guard let tab = own ?? (ownedElsewhere || NSApp.keyWindow !== window ? nil : store.selected) else { return }
        kubernetesFollowRecorder?(follow, end, tab)
        if end.asksWhy, let reason = end.reason {
            let alert = KubeAttentionAlert(ref: follow.ref, reason: reason, said: end.text)
            tab.kubeAlerts.removeAll { $0.id == alert.id }
            tab.kubeAlerts.insert(alert, at: 0)
            markClusterFailure(end.text, on: tab)
            kubernetesAttentionChanged()
            return
        }
        guard tab.activity.clusterFollowEnded(end.text, failed: end.failed, visible: isVisible(tab)) else { return }
        notifyUnlessHeld(tab, note: end.text, mark: end.failed ? .failed : .done)
        updateAttentionBadge()
    }

    /// The window whose strip has the tab `id`, if any does.
    package static func windowHolding(tab id: UUID?) -> TerminalWindowController? {
        guard let id else { return nil }
        return NSApp.windows.lazy.compactMap { $0.windowController as? TerminalWindowController }.first { $0.store.tabs.contains { $0.id == id } }
    }

    /// A tab's checkout as a binding is keyed: its real path.
    package func kubernetesCheckoutKey(_ tab: Tab) -> String? { tab.checkoutSource.map { KubeBindingStore.key($0.root) } }

    /// Which checkouts have a tab here, and the selected tab's — nothing
    /// while the marks are off, so nothing is followed for them.
    package func reportKubernetesCheckouts() {
        let attention = KubeAttentionWatches.shared
        guard Settings.shared.kubernetesNotifyOnFailure else {
            attention.report(ObjectIdentifier(self), open: [], selected: nil)
            return
        }
        let open = Set(store.tabs.compactMap(kubernetesCheckoutKey))
        attention.report(ObjectIdentifier(self), open: open, selected: store.selected.flatMap(kubernetesCheckoutKey))
    }

    /// The window is going: its checkouts no longer keep watches open.
    package func forgetKubernetesCheckouts() {
        KubeAttentionWatches.shared.forget(ObjectIdentifier(self))
    }

    /// A scope's marks: each raised one on the checkout's tab — the
    /// selected one when it is the checkout's, else its agent's (Ask Why
    /// goes there), else the first —; cleared ones taken off every tab of
    /// it, the mark itself once nothing behind it stands.
    package func applyKubernetesAttention(_ event: KubeAttentionWatches.Event) {
        let keys = Set(event.checkouts)
        let tabs = store.tabs.filter { kubernetesCheckoutKey($0).map(keys.contains) == true }
        guard !tabs.isEmpty else { return }
        if !event.change.cleared.isEmpty {
            let gone = Set(event.change.cleared.map(\.id))
            for tab in tabs where tab.kubeAlerts.contains(where: { gone.contains($0.id) }) {
                tab.kubeAlerts.removeAll { gone.contains($0.id) }
                guard tab.kubeAlerts.isEmpty else { continue }
                if tab.activity.clusterRecovered() { AttentionNotifier.withdraw(tab: tab) } else { AttentionNotifier.withdrawSide(tab: tab) }
            }
        }
        for alert in event.change.raised {
            for key in keys {
                let mine = tabs.filter { kubernetesCheckoutKey($0) == key }
                guard
                    let tab = mine.first(where: { $0 === store.selected }) ?? mine.first(where: { $0.agent != nil }) ?? mine.first
                else { continue }
                tab.kubeAlerts.removeAll { $0.id == alert.id }
                tab.kubeAlerts.insert(alert, at: 0)
                markClusterFailure(alert.note, on: tab)
            }
        }
        kubernetesAttentionChanged()
    }

    /// Each tab's "not watched": its checkout's state, when it has one.
    package func updateKubernetesNotWatched(_ states: [String: KubeAttentionWatches.State]) {
        for tab in store.tabs {
            let why = kubernetesCheckoutKey(tab).flatMap { states[$0]?.notWatched }
            if tab.kubeNotWatched != why { tab.kubeNotWatched = why }
        }
    }

    /// Ask Why on a tab's mark: the brief of what failed last there —
    /// GETs through the context's proxy in a background slot, no Secret,
    /// scrubbed (`KubeAgentBriefing`), the checkout's deployed commit with
    /// it — in the Ask Agent sheet, that tab's agent first.
    package func askWhy(onMarkOf tab: Tab) {
        guard let alert = tab.kubeAlerts.first else { return NSSound.beep() }
        let model = KubernetesModel.shared
        let checkout = tab.checkoutSource?.root
        kubernetesAttentionProblem = nil
        Task { @MainActor [weak self] in
            guard let list = await model.contextsForAgents(), let context = list.context(named: alert.ref.context) else {
                self?.reportKubernetesAttention("Kubernetes is off, or \(alert.ref.context) is no longer in the kubeconfig.")
                return
            }
            let said = KubeBriefContext(name: context.name, production: context.isProduction, writable: context.isWritable)
            do {
                var brief = try await KubeAgentBriefing.brief(
                    alert.ref, client: model.attentionClient(for: context), context: said, discovery: model.knownDiscovery(of: context))
                if let checkout { brief = await KubeAgentBriefing.withDeployedCommit(brief, checkout: checkout) }
                guard let self else { return }
                if let recorder = self.kubernetesBriefRecorder { return recorder(brief, tab) }
                self.presentKubernetesBrief(brief, preferring: tab)
            } catch {
                let why = (error as? KubeBriefProblem)?.description ?? KubernetesModel.said(error)
                self?.reportKubernetesAttention("Couldn't read \(alert.object) for Ask Why: \(why)")
            }
        }
    }

    private func reportKubernetesAttention(_ problem: String) {
        kubernetesAttentionProblem = problem
        guard !AppEnvironment.isIsolated, let window else { return }
        let alert = NSAlert()
        alert.messageText = "Ask Why"
        alert.informativeText = problem
        alert.beginSheetModal(for: window) { _ in }
    }

    /// The tab menu's item for a mark: Ask an Agent Why… about what failed last.
    package func kubernetesAttentionMenuItem(for tab: Tab) -> NSMenuItem? {
        guard let alert = tab.kubeAlerts.first else { return nil }
        return ClosureMenuItem("Ask an Agent Why… (\(alert.object) \(alert.reason))") { [weak self] in self?.askWhy(onMarkOf: tab) }
    }
}

// MARK: A bound release upgraded from the checkout's chart (stage 3a)

extension TerminalWindowController: KubeHelmUpgradeHost {
    package func askHelmUpgrade(_ confirmation: KubeWriteConfirmation) async -> String? {
        guard let window else { return nil }
        return await WriteConfirmation(
            title: confirmation.title, scope: confirmation.scope, production: confirmation.production, detail: confirmation.detail,
            button: confirmation.button, typedName: confirmation.typedName, critical: confirmation.production || confirmation.typedName != nil
        ).ask(on: window)
    }

    package func askHelmUpgrade(_ title: String, _ detail: String, _ button: String) async -> Bool {
        guard let window else { return false }
        return await WriteConfirmation.splittingProduction(title: title, detail: detail, button: button).ask(on: window) != nil
    }

    /// The diff in the right-hand pane, where a manifest's diff shows.
    package func showHelmDiff(_ session: KubeHelmUpgradeSession) {
        kubernetesManifest.helm = session
        kubernetesManifest.showsHelm = true
        rightPane.manifestOpened = true
        rightPane.mode = .manifest
        // A zoomed column hides the slot: what was asked for must show.
        if zoomedColumn != nil { setZoomed(nil) }
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    package func runHelmUpgrade(_ command: String, in context: KubeContext, namespace: String) {
        runKubernetesCommand(command, in: context, namespace: namespace)
    }
}
