import AppKit
import SwiftUI

/// Saved layouts (TERM-N2): an island kept by name — its tabs, panes,
/// folders relative to the checkout, agents, startup commands, colours —
/// and opened again in any checkout as a new island: File ▸ Save Tabs as
/// Layout… and Open Layout…, ⌘K's rows, New Task's Layout. Kept in
/// Overterm's support folder (`SavedLayouts`), never in a repository. A
/// pane pinned to a production context has its command typed and its
/// Return left to the person.
extension TerminalWindowController {
    // MARK: Saving

    /// What Save Tabs as Layout… keeps: the selected tab's island, else the
    /// selected tab alone.
    package func tabsForLayout() -> [Tab] {
        guard let selected = store.selected else { return [] }
        if let group = store.group(of: selected) { return store.tabs(in: group) }
        return [selected]
    }

    /// The checkout `tab` is in, as the sidebar reads it; its folder when it is in none.
    package func layoutCheckout(of tab: Tab?) -> URL? {
        if let root = tab?.checkoutSource?.root { return root }
        guard let folder = tab?.terminal.workingDirectory ?? tab?.workingDirectory else { return nil }
        return FileTreeModel.treeRoot(for: folder)
    }

    /// `tabs` as a layout, folders relative to `checkout`: each pane's
    /// agent as the light tick read it, else its running command, and its
    /// Kubernetes pin by name. Named and coloured by its island.
    package func layout(of tabs: [Tab], checkout: URL, name: String) -> SavedLayout {
        let root = checkout.standardizedFileURL.path
        let island = tabs.first.flatMap { store.group(of: $0) }
        return SavedLayout(
            name: name, color: island?.color.rawValue,
            tabs: tabs.map { tab in
                let single = tab.terminals.count == 1
                return SavedLayout.Tab(
                    title: tab.customTitle, color: tab.color?.rawValue,
                    panes: SavedLayout.Pane(tab.splits) { pane in
                        let agent = tab.resume(of: pane)?.agent ?? (single ? tab.agent : nil)
                        let pin = Self.savedKubePin(pane)
                        return SavedLayout.Leaf(
                            folder: SavedLayout.folder(pane.workingDirectory ?? tab.workingDirectory, relativeTo: root), agent: agent,
                            command: agent == nil ? blocks(of: pane).ledger.running?.command : nil, kubeContext: pin?.context,
                            kubeNamespace: pin?.namespace, isolation: pane.sandbox.isolation)
                    },
                    focusedPane: tab.isSplit ? tab.terminals.firstIndex { $0 === tab.terminal } : nil)
            })
    }

    @objc package func saveTabsAsLayout(_ sender: Any?) {
        let tabs = tabsForLayout()
        guard let checkout = layoutCheckout(of: store.selected), !tabs.isEmpty else { return NSSound.beep() }
        let suggested = store.selected.flatMap { store.group(of: $0)?.name } ?? store.selected?.title ?? checkout.lastPathComponent
        let draft = layout(of: tabs, checkout: checkout, name: suggested)
        let existing = Set(SavedLayouts.load().map(\.name))
        presentSheet { [weak self] close in
            SaveLayoutView(
                draft: draft, checkout: checkout.lastPathComponent, existing: existing,
                onSave: { layout in
                    guard let self else { return nil }
                    if let problem = self.keepLayout(layout) { return problem }
                    close()
                    return nil
                },
                onCancel: close)
        }
    }

    /// Kept under its name; an error's words, or nil.
    @discardableResult
    package func keepLayout(_ layout: SavedLayout) -> String? {
        guard let name = SavedLayout.cleanName(layout.name) else { return "A layout needs a name." }
        var named = layout
        named.name = name
        do {
            try SavedLayouts.save(named)
        } catch {
            return "Couldn’t keep the layout: \(error.localizedDescription)"
        }
        restockPalette()
        return nil
    }

    // MARK: Opening

    @objc package func openLayoutPicker(_ sender: Any?) {
        let layouts = SavedLayouts.load()
        guard !layouts.isEmpty else {
            let save = KeyHints.key("layouts.save").map { " (\($0))" } ?? ""
            return alert("No saved layouts", "Arrange an island’s tabs and panes, then File ▸ Save Tabs as Layout…\(save) keeps them by name.")
        }
        guard let checkout = layoutCheckout(of: store.selected) else { return NSSound.beep() }
        presentSheet { [weak self] close in
            OpenLayoutView(
                layouts: layouts, checkout: checkout.path,
                onOpen: { layout in
                    close()
                    self?.openLayout(layout, in: checkout)
                },
                onDelete: { layout in
                    close()
                    Task { @MainActor [weak self] in await self?.deleteLayout(layout, reopen: true) }
                },
                onCancel: close)
        }
    }

    /// Asked, then forgotten. `reopen`: the picker shown again after.
    package func deleteLayout(_ layout: SavedLayout, reopen: Bool = false) async {
        let asked = await WriteConfirmation(
            title: "Delete the layout “\(layout.name)”?", scope: nil,
            detail: "\(layout.summary). The tabs open now are left as they are; only the saved layout goes.", button: "Delete", destroys: true
        ).ask(on: window)
        guard asked != nil else { return }
        try? SavedLayouts.remove(named: layout.name)
        restockPalette()
        if reopen, !SavedLayouts.load().isEmpty { openLayoutPicker(nil) }
    }

    /// ⌘K: each saved layout opened in the selected tab's checkout.
    package func layoutPaletteItems() -> [PaletteItem] {
        let checkout = layoutCheckout(of: store.selected)
        return SavedLayouts.load().map { layout in
            PaletteItem(
                id: "a.layout.\(layout.name)", group: .action, title: "Open Layout \(layout.name)",
                subtitle: "\(layout.summary)" + (checkout.map { " — in \($0.lastPathComponent)" } ?? ""), symbol: "rectangle.split.3x1"
            ) { [weak self] _, _ in
                guard let self, let checkout = self.layoutCheckout(of: self.store.selected) else { return }
                self.openLayout(layout, in: checkout)
            }
        }
    }

    /// The layout's tabs in `checkout`, after the selected tab, as a new
    /// island named `island` (else the layout's name). `joining`: a tab
    /// that goes first in it (New Task's own). Each pane in its folder —
    /// one missing, the checkout's root —, its agent started as a new tab's
    /// is (Terraform's guard and all), else its command typed: run, but on
    /// a pane pinned to production, or one whose pin couldn't be made
    /// again, left for the person's Return. Returns the tabs it opened.
    @discardableResult
    /// `isolation`: New Task's, for every agent pane — a pane saved
    /// sandboxed is sandboxed whatever it says.
    package func openLayout(
        _ layout: SavedLayout, in checkout: URL, island: String? = nil, joining first: Tab? = nil, isolation: AgentIsolation = .none
    ) -> [Tab] {
        let root = checkout.standardizedFileURL.path
        let fontSize = store.selected?.terminal.inheritedSettings().fontSize
        let pinned = layout.tabs.contains { $0.panes.leaves.contains { $0.kubeContext != nil } }
        let kube = pinned ? Self.kubernetesRestoreList() : nil
        func folderExists(_ path: String) -> Bool {
            var isDirectory: ObjCBool = false
            return FileManager.default.fileExists(atPath: path, isDirectory: &isDirectory) && isDirectory.boolValue
        }
        func makePane(_ leaf: SavedLayout.Leaf) -> TerminalView {
            let folder = SavedLayout.resolve(leaf.folder, in: root, exists: folderExists)
            var outcome: KubeTerminalRestore.Outcome?
            if let context = leaf.kubeContext, let kube {
                let wanted = KubeTerminalPin(
                    context: context, cluster: "", user: "", namespace: leaf.kubeNamespace, displayName: context, isProduction: false)
                outcome = KubeTerminalRestore.pane(wanted, list: kube.list, kubeconfigs: kube.files)
            }
            let boxed: AgentIsolation = leaf.isolation == .sandbox || isolation == .sandbox ? .sandbox : .none
            let agent = leaf.agent.map {
                agentCommand(
                    $0, in: URL(fileURLWithPath: folder, isDirectory: true), kubePin: outcome?.pin, kubeLost: outcome?.lost != nil, isolation: boxed)
            }
            let hold = outcome?.pin?.isProduction == true || outcome?.lost != nil
            let command = leaf.command.map { line in outcome.flatMap { KubeTerminalLaunch.pinnedLine(line, environment: $0.environment) } ?? line }
            let input = SavedLayout.startInput(agentCommand: agent?.command, command: command, holdReturn: hold)
            // An isolated run starts no agent of the person's: the line is recorded, not typed.
            let typed = AppEnvironment.isIsolated && agent != nil ? nil : input
            let pane = TerminalView(
                workingDirectory: folder, initialInput: typed, fontSize: fontSize, environment: outcome?.environment ?? [:], kubePin: outcome?.pin,
                kubePinLost: outcome?.lost)
            pane.terraformAgentGuard = agent?.launch ?? .none
            pane.killGuard = agent?.kills ?? .none
            pane.policyGuard = agent?.policy ?? .none
            pane.sandbox = agent?.sandbox ?? .none
            if AppEnvironment.isIsolated, let input { layoutStartInputs[ObjectIdentifier(pane)] = input }
            return pane
        }
        var opened: [Tab] = []
        var anchor = first ?? store.selected
        for saved in layout.tabs {
            var made: [TerminalView] = []
            var agents: [Agent?] = []
            let tree = saved.panes.tree { leaf -> TerminalView in
                let pane = makePane(leaf)
                made.append(pane)
                agents.append(leaf.agent)
                return pane
            }
            guard let firstPane = made.first else { continue }
            let agent = agents.lazy.compactMap { $0 }.first
            addTab(firstPane, .folder, agent: agent, after: anchor, in: firstPane.workingDirectory, joining: .loose)
            guard let tab = tab(containing: firstPane) else { continue }
            if made.count > 1 {
                made.dropFirst().forEach { wire($0, in: tab) }
                tab.setSplits(tree)
                refreshHost(tab)
                if let i = saved.focusedPane, made.indices.contains(i) {
                    tab.focus(made[i])
                    refreshHost(tab)
                }
            }
            for (pane, agent) in zip(made, agents) {
                if let agent { tab.paneResumes[ObjectIdentifier(pane)] = AgentResume(agent: agent, isolation: pane.sandbox.isolation) }
            }
            tab.customTitle = saved.title
            tab.color = saved.color.flatMap(TabColor.init(rawValue:))
            if agent != nil { Start.shared.note(.agentTabStarted) }
            opened.append(tab)
            anchor = tab
        }
        guard !opened.isEmpty || first != nil else { return [] }
        let members = (first.map { [$0] } ?? []) + opened
        if let first { store.removeFromGroup([first]) }
        store.addToNewGroup(members, name: island ?? layout.name, color: layout.color.flatMap(TabColor.init(rawValue:)))
        if kube != nil { followKubernetesPins() }
        if let shown = first ?? opened.first { store.select(shown) }
        return opened
    }
}

/// Save Tabs as Layout…: its name, and each pane's startup command — what
/// it is running now, offered, changed or cleared here.
package struct SaveLayoutView: View {
    package let draft: SavedLayout
    package let checkout: String
    /// The names kept already: one typed again replaces it, said.
    package let existing: Set<String>
    package let onSave: (SavedLayout) -> String?
    package let onCancel: () -> Void

    @State private var name = ""
    @State private var commands: [[String]] = []
    @State private var error: String?

    package init(draft: SavedLayout, checkout: String, existing: Set<String>, onSave: @escaping (SavedLayout) -> String?, onCancel: @escaping () -> Void) {
        self.draft = draft
        self.checkout = checkout
        self.existing = existing
        self.onSave = onSave
        self.onCancel = onCancel
    }

    private var replaces: Bool { SavedLayout.cleanName(name).map(existing.contains) == true }

    package var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Save Tabs as Layout").font(.headline)
            Text(verbatim: "Its folders are kept relative to \(checkout), so it opens the same in any checkout. Kept by Overterm, not in the repository.")
                .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            TextField("Name", text: $name, prompt: Text("server + tests"))
                .accessibilityIdentifier("layout.name")
            if replaces {
                Text(verbatim: "Replaces the layout called \(name.trimmingCharacters(in: .whitespaces)).").font(.caption).foregroundStyle(.orange)
            }
            ScrollView {
                VStack(alignment: .leading, spacing: 10) {
                    ForEach(Array(draft.tabs.enumerated()), id: \.offset) { t, tab in
                        VStack(alignment: .leading, spacing: 4) {
                            Text(verbatim: tab.title ?? "Tab \(t + 1)").font(.subheadline.weight(.semibold))
                            ForEach(Array(tab.panes.leaves.enumerated()), id: \.offset) { p, leaf in
                                HStack(spacing: 6) {
                                    Text(verbatim: leaf.folder.isEmpty ? "./" : leaf.folder)
                                        .font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(.secondary)
                                        .lineLimit(1).truncationMode(.head).frame(width: 110, alignment: .leading)
                                    if let context = leaf.kubeContext { Text(verbatim: "⎈ \(context)").font(.caption).foregroundStyle(.secondary) }
                                    if let agent = leaf.agent {
                                        Text(verbatim: "starts \(agent.name)").font(.callout)
                                    } else {
                                        TextField("Startup command", text: binding(t, p), prompt: Text("nothing — a shell"))
                                            .textFieldStyle(.roundedBorder)
                                            .accessibilityIdentifier("layout.command.\(t).\(p)")
                                    }
                                }
                            }
                        }
                    }
                }
            }
            .frame(maxHeight: 280)
            Text("A pane pinned to a production context gets its command typed; Return is yours.")
                .font(.caption).foregroundStyle(.secondary)
            if let error { Text(error).font(.callout).foregroundStyle(.red) }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel, action: onCancel).keyboardShortcut(.cancelAction)
                Button(replaces ? "Replace" : "Save") { save() }
                    .keyboardShortcut(.defaultAction)
                    .disabled(SavedLayout.cleanName(name) == nil)
            }
        }
        .padding(20)
        .frame(width: 480)
        .onAppear {
            name = draft.name
            commands = draft.tabs.map { $0.panes.leaves.map { $0.command ?? "" } }
        }
    }

    private func binding(_ t: Int, _ p: Int) -> Binding<String> {
        Binding(
            get: { commands.indices.contains(t) && commands[t].indices.contains(p) ? commands[t][p] : "" },
            set: { value in
                guard commands.indices.contains(t), commands[t].indices.contains(p) else { return }
                commands[t][p] = value
            })
    }

    private func save() {
        var layout = draft
        layout.name = name
        layout.tabs = draft.tabs.enumerated().map { t, tab in
            var tab = tab
            tab.panes = tab.panes.mapLeaves { p, leaf in
                var leaf = leaf
                if leaf.agent == nil, commands.indices.contains(t), commands[t].indices.contains(p) {
                    leaf = SavedLayout.Leaf(
                        folder: leaf.folder, agent: nil, command: commands[t][p], kubeContext: leaf.kubeContext, kubeNamespace: leaf.kubeNamespace)
                }
                return leaf
            }
            return tab
        }
        error = onSave(layout)
    }
}

/// Open Layout…: the saved layouts, each opened in the selected tab's checkout.
package struct OpenLayoutView: View {
    package let layouts: [SavedLayout]
    package let checkout: String
    package let onOpen: (SavedLayout) -> Void
    package let onDelete: (SavedLayout) -> Void
    package let onCancel: () -> Void

    @State private var picked: String?

    package init(
        layouts: [SavedLayout], checkout: String, onOpen: @escaping (SavedLayout) -> Void, onDelete: @escaping (SavedLayout) -> Void,
        onCancel: @escaping () -> Void
    ) {
        self.layouts = layouts
        self.checkout = checkout
        self.onOpen = onOpen
        self.onDelete = onDelete
        self.onCancel = onCancel
    }

    private var selected: SavedLayout? { layouts.first { $0.name == picked } }

    package var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Open Layout").font(.headline)
            Text(verbatim: "In \(checkout), as a new group of tabs.").font(.callout).foregroundStyle(.secondary)
                .lineLimit(1).truncationMode(.head)
            List(layouts, selection: $picked) { layout in
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: layout.name)
                    Text(verbatim: layout.summary).font(.caption).foregroundStyle(.secondary)
                }
                .tag(layout.name)
            }
            .frame(height: 200)
            HStack {
                Button("Delete…") { selected.map(onDelete) }.disabled(selected == nil)
                Spacer()
                Button("Cancel", role: .cancel, action: onCancel).keyboardShortcut(.cancelAction)
                Button("Open") { selected.map(onOpen) }.keyboardShortcut(.defaultAction).disabled(selected == nil)
            }
        }
        .padding(20)
        .frame(width: 420)
        .onAppear { picked = layouts.first?.name }
    }
}
