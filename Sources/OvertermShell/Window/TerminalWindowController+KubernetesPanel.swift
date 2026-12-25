import AppKit
import Combine

// MARK: The rail's Kubernetes panel and the right slot (docs/design/kubernetes/analysis.md, Section 6, 3.1–3.2)

extension TerminalWindowController {
    /// The panel follows the selected tab's checkout and reads only while
    /// it is the panel on screen; a pod picked takes the right slot.
    package func wireKubernetesPanel() {
        kubernetesPanel.openReview = { [weak self] source, root in self?.openReview(source, in: root) }
        kubernetesPanel.helmHost = self
        kubernetesPanel.gitOpsHost = self
        kubernetesPanel.showSlot = { [weak self] in self?.showKubernetesSlot() }
        kubernetesPanel.currentTab = { [weak self] in self?.store.selected?.id }
        kubernetesPanel.offerForward = { [weak self] offer, checkout in self?.openForwardOffer(offer, checkout: checkout) }
        diff.$root
            .combineLatest(store.$selectedID)
            .sink { [weak self] root, _ in
                // @Published fires before the value lands; the root given is the new one.
                DispatchQueue.main.async { self?.updateKubernetesCheckout(root: root) }
            }
            .store(in: &cancellables)
        sidebarPanel.$panel
            .sink { [weak self] panel in DispatchQueue.main.async { self?.updateKubernetesPanelVisibility(panel: panel) } }
            .store(in: &cancellables)
        // The checkout's git moved (a commit, another branch, a fetch): the
        // rail's "has this branch reached the cluster" asks its HEAD again
        // (gitops.md 4.3) — a few local git calls, only while it shows a
        // match. Only what moved: the diff refreshes at every save, and
        // republishes these each time, changed or not.
        diff.$branch.combineLatest(diff.$head, diff.$comparison, diff.$remoteRefsMoved)
            .map { KubeCheckoutGit(branch: $0, head: $1, comparison: $2, remoteRefsMoved: $3) }
            .removeDuplicates()
            .dropFirst()
            .debounce(for: .milliseconds(500), scheduler: DispatchQueue.main)
            .sink { [weak self] _ in self?.kubernetesPanel.gitOps.headMayHaveMoved() }
            .store(in: &cancellables)
        // An agent's `k8s_` call: its pane's tab's checkout, in any window —
        // its agent's folder read again at the call's start while its window
        // is off screen, then asked as the tab says it.
        KubeMCP.paneFollow = { tag in _ = await TerminalWindowController.paneCheckout(tag) }
        KubeMCP.paneCheckout = { tag in TerminalWindowController.knownCheckout(ofPane: tag) }
    }

    /// The selected tab's checkout, as the diff, Ask Why and agents'
    /// tools (`KubeMCP.paneCheckout`) have it: `Tab.checkoutSource`'s root
    /// — an attached checkout, else where its agent works, else the shell's.
    package var kubernetesCheckout: URL? { store.selected?.checkoutSource?.root }

    /// `root` (the diff's, which follows the same) only says when to look again.
    package func updateKubernetesCheckout(root _: URL?) {
        let folder = kubernetesCheckout
        if kubernetesPanel.checkout != folder { kubernetesPanel.checkout = folder }
    }

    /// On screen: the sidebar open on the panel, Kubernetes on, the window
    /// itself visible (a covered or minimized one reads nothing).
    package func updateKubernetesPanelVisibility(panel: SidebarPanel? = nil) {
        let shown =
            sidebarPanelOnScreen && (panel ?? sidebarPanel.panel) == .kubernetes && Settings.shared.kubernetesEnabled
            && kubernetesPage.windowVisible && window != nil
        if kubernetesPanel.panelVisible != shown { kubernetesPanel.panelVisible = shown }
        // The right slot's pod reads only while the window is on screen too.
        let window = kubernetesPage.windowVisible && self.window != nil
        if kubernetesPanel.windowVisible != window { kubernetesPanel.windowVisible = window }
    }

    /// The rail's helm: the sidebar, on the Kubernetes panel.
    @objc package func showKubernetesPanel(_ sender: Any?) {
        guard Settings.shared.kubernetesEnabled else { return }
        if hidesShownPanel(.kubernetes, sender: sender) { return }
        openSidebarPanel()
        sidebarPanel.panel = .kubernetes
        updateKubernetesPanelVisibility(panel: .kubernetes)
    }

    /// The pod picked, in the right-hand pane — which takes the slot (`RightSlot`).
    package func showKubernetesSlot() {
        rightPane.kubernetesOpened = true
        rightPane.mode = .kubernetes
        // A zoomed column hides the slot: what was asked for must show.
        if zoomedColumn != nil { setZoomed(nil) }
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    package func kubernetesPanelSettingsChanged() {
        if !Settings.shared.kubernetesEnabled {
            if sidebarPanel.panel == .kubernetes { sidebarPanel.panel = .files }
            if rightPane.mode == .kubernetes { rightPane.mode = .changes }
            rightPane.kubernetesOpened = false
        }
        // The rail lists its icons from the setting: drawn again.
        sidebarPanel.objectWillChange.send()
        updateKubernetesPanelVisibility()
        // The attention watches follow kubernetes.notifyOnFailure and backgroundWatches.
        reportKubernetesCheckouts()
        KubeAttentionWatches.shared.refresh()
    }

    /// The agents Ask Why's brief is offered to, in order: the agents in a
    /// tab of the checkout bound to the brief's namespace (3.4) — it has
    /// the code that failed — then the selected tab's, then the window's others.
    package func kubernetesBriefTargets(_ brief: KubeAgentBrief) -> [Tab] {
        let bound = Set(
            KubeBindingStore.shared.bindings(on: brief.context, namespace: brief.namespace).map(\.checkout) + [brief.checkout].compactMap { $0 })
        return KubeBriefTargets.ordered(
            store.tabs.filter { $0.askableAgent != nil }, selected: store.selected, checkout: { $0.checkoutSource.map { KubeBindingStore.key($0.root) } },
            bound: bound, first: brief.checkout)
    }
}

// MARK: The rail's GitOps part, through the page's guard path (gitops.md 4.5)

extension TerminalWindowController: KubeGitOpsPanelHost {
    /// The page's contexts, read when they weren't: `write` and its checks
    /// find the context there (a few seconds at most, else the page says
    /// it has no such context).
    private func kubernetesContextsLoaded() async {
        let model = kubernetesPage.model
        guard !model.contextsRead else { return }
        model.reloadContexts()
        for _ in 0..<50 where !model.contextsRead { try? await Task.sleep(for: .milliseconds(100)) }
    }

    package func gitOpsWrite(_ verb: KubeWriteVerb, on ref: KubeObjectRef) async {
        await kubernetesContextsLoaded()
        kubernetesPage.write(verb, on: ref)
    }

    package func gitOpsTabWrite(_ verb: KubeProcessVerb, on ref: KubeObjectRef) async {
        await kubernetesContextsLoaded()
        kubernetesPage.runTabWrite(verb, on: ref)
    }

    /// The page on the binding's context, the object's list and its detail.
    package func gitOpsOpenOnPage(_ ref: KubeObjectRef) async {
        await kubernetesContextsLoaded()
        let model = kubernetesPage.model
        if model.selectedName != ref.context { model.select(ref.context) }
        showKubernetesPage()
        for _ in 0..<100 where model.selectedName != ref.context || model.catalog.kind(fullName: ref.kind.fullName) == nil {
            try? await Task.sleep(for: .milliseconds(100))
        }
        kubernetesPage.openFromOverview(kind: ref.kind.fullName, KubeRowID(namespace: ref.namespace, name: ref.name), from: .gitops)
    }

    /// The page on the binding's context, its GitOps section, the app read
    /// from marks in its detail: the app's namespaces added to the page's
    /// scope when it doesn't hold them — the section reads only what is in
    /// it. A context the page's list hasn't (one added since it was read)
    /// is read again once; still not there, the page says so and nothing
    /// else changes — never another cluster's scope or section.
    package func gitOpsOpenMarked(_ ref: KubeMarkedDetailRef, namespaces: [String]) async {
        await kubernetesContextsLoaded()
        let model = kubernetesPage.model
        if model.contexts.context(named: ref.context) == nil {
            model.reloadContexts()
            for _ in 0..<50 where model.contexts.context(named: ref.context) == nil { try? await Task.sleep(for: .milliseconds(100)) }
        }
        if model.selectedName != ref.context { model.select(ref.context) }
        showKubernetesPage()
        for _ in 0..<100 where model.selectedName != ref.context { try? await Task.sleep(for: .milliseconds(100)) }
        guard model.selectedName == ref.context else {
            kubernetesPage.commandProblem = "\(ref.context) isn't among the page's contexts: \(ref.key.instance) isn't opened on another one."
            return
        }
        let missing = namespaces.filter { !model.scope.includes($0) }
        if !missing.isEmpty { model.setScope(.of((model.scope.names ?? []) + missing)) }
        kubernetesPage.showSection(.gitops)
        kubernetesPage.openMarkedApp(ref)
    }

    package func gitOpsAskWhy(_ ref: KubeObjectRef, extra: [AskAgentModel.Part]) async {
        await kubernetesContextsLoaded()
        kubernetesPage.askWhy(ref, extra: extra)
    }

    package func gitOpsAskWhyMarked(_ app: KubeMarkedRanked, context: String, lead: String, whereApplication: String, scope: String) async {
        await kubernetesContextsLoaded()
        kubernetesPage.askWhyMarked(app, context: context, lead: lead, whereApplication: whereApplication, scope: scope)
    }

    package var gitOpsWriteStatus: AnyPublisher<KubeWriteStatus?, Never> { kubernetesPage.$writeStatus.eraseToAnyPublisher() }
}

/// What the diff knows of the checkout's git that the rail's GitOps answers depend on.
private struct KubeCheckoutGit: Equatable {
    var branch: String?
    var head: String?
    var comparison: DiffModel.BranchComparison?
    var remoteRefsMoved: Int
}

extension TerminalWindowController {
    /// A forward set's running forward offered (K8S-N2): its URL as a
    /// variable of the checkout's API environment, asked first; a
    /// database's address in the Database form — its password typed there,
    /// into the keychain, never read from the cluster for this.
    package func openForwardOffer(_ offer: KubeForwardSetOffer, checkout: URL) {
        switch offer {
        case .apiVariable(let name, let value):
            addVariableToAPI(name: name, value: value, checkout: checkout, what: "the forward's address")
        case .database(let kind, let host, let port, let name):
            var connection = DatabaseConnection(name: name, kind: kind)
            connection.host = host
            connection.port = port
            newDatabaseConnection(from: DockerDatabaseGuess.Guess(connection: connection, password: nil))
        }
    }
}
