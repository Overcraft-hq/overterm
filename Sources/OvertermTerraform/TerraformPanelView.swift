import SwiftUI

/// What the panel's verbs do, the window's way.
package struct TerraformPanelActions {
    /// A shell tab with its folder at the root (4.9): no `TF_WORKSPACE`.
    package var openTerminal: (TerraformRootCard) -> Void
    /// The root's first `.tf` file in the editor.
    package var openFile: (URL) -> Void
    /// `terraform validate` of the root (stage 1a's, credentials stripped).
    package var validate: (TerraformRootCard) -> Void
    /// Overterm's plan, in the right slot (stage 1d).
    package var plan: (TerraformRootCard) -> Void
    /// Init, the fetch list shown first (4.13).
    package var initialize: (TerraformRootCard) -> Void
    /// The workspace chip's menu (4.9).
    package var chooseWorkspace: (TerraformRootCard) -> Void
    /// The root's last plan, shown in the slot.
    package var showPlan: (TerraformPlanRun) -> Void
    /// A destroy plan, asked first (2a).
    package var planDestroy: (TerraformRootCard) -> Void = { _ in }
    /// An apply going in this root, shown in the slot with its Stop (4.7).
    package var showApply: (TerraformApplyRun) -> Void = { _ in }
    /// The root's state and outputs, masked, in the slot (2.4, stage 2c).
    package var showState: (TerraformRootCard) -> Void = { _ in }
    /// Check Drift: a refresh-only plan (2.6, stage 2d).
    package var checkDrift: (TerraformRootCard) -> Void = { _ in }
    /// `terraform test` of the root, in the slot (2.9, stage 2d).
    package var test: (TerraformRootCard) -> Void = { _ in }
    package var showTest: (TerraformTestRun) -> Void = { _ in }
    /// Var Files…: the root's `.tfvars` ticked for its plans, before any (TF-U4).
    package var chooseVarFiles: (TerraformRootCard) -> Void = { _ in }
    /// A terminal in the root with a line typed, never run (TF-U2).
    package var typeInTerminal: (TerraformRootCard, String) -> Void = { _, _ in }
    /// A file at a line: the card's validate result (TF-U11).
    package var openFileAt: (URL, Int?) -> Void = { _, _ in }
    /// A page in the browser column: an HCP root's workspace (TF-G6).
    package var openURL: (URL) -> Void = { _ in }
    /// Upgrade Providers… / Add Missing Providers…: the lock file written, asked every time (TF-G5).
    package var writeLockFile: (TerraformRootCard, TerraformCommands.LockFileWrite) -> Void = { _, _ in }
    /// Find Resources to Import…: `terraform query`, asked every time (TF-N5).
    package var query: (TerraformRootCard) -> Void = { _ in }
    /// Lint (TF-N2): tflint, trivy and checkov where installed, over the root's files, on a press.
    package var lint: (TerraformRootCard) -> Void = { _ in }
    /// File ▸ Open Folder…, offered with no checkout here (onboarding 7.5).
    package var openFolder: () -> Void = {}
    /// Terminal in This Unit (TF-G7): a shell tab in a Terragrunt unit's
    /// folder, named by its path. Nothing of Overterm's runs terragrunt.
    package var openUnitTerminal: (URL, String) -> Void = { _, _ in }
    /// Root Settings…: its `terraform.roots` entry in a form (SET-U9).
    package var rootSettings: (TerraformRootCard) -> Void = { _ in }

    package init(
        openTerminal: @escaping (TerraformRootCard) -> Void, openFile: @escaping (URL) -> Void, validate: @escaping (TerraformRootCard) -> Void, plan: @escaping (TerraformRootCard) -> Void,
        initialize: @escaping (TerraformRootCard) -> Void, chooseWorkspace: @escaping (TerraformRootCard) -> Void, showPlan: @escaping (TerraformPlanRun) -> Void,
        planDestroy: @escaping (TerraformRootCard) -> Void = { _ in }, showApply: @escaping (TerraformApplyRun) -> Void = { _ in }, showState: @escaping (TerraformRootCard) -> Void = { _ in },
        checkDrift: @escaping (TerraformRootCard) -> Void = { _ in }, test: @escaping (TerraformRootCard) -> Void = { _ in }, showTest: @escaping (TerraformTestRun) -> Void = { _ in },
        chooseVarFiles: @escaping (TerraformRootCard) -> Void = { _ in }, typeInTerminal: @escaping (TerraformRootCard, String) -> Void = { _, _ in },
        openFileAt: @escaping (URL, Int?) -> Void = { _, _ in }, openURL: @escaping (URL) -> Void = { _ in }, openFolder: @escaping () -> Void = {}
    ) {
        self.openFolder = openFolder
        self.openURL = openURL
        self.chooseVarFiles = chooseVarFiles
        self.typeInTerminal = typeInTerminal
        self.openFileAt = openFileAt
        self.openTerminal = openTerminal
        self.openFile = openFile
        self.validate = validate
        self.plan = plan
        self.initialize = initialize
        self.chooseWorkspace = chooseWorkspace
        self.showPlan = showPlan
        self.planDestroy = planDestroy
        self.showApply = showApply
        self.showState = showState
        self.checkDrift = checkDrift
        self.test = test
        self.showTest = showTest
    }
}

/// The rail's Terraform panel (analysis 6.1, 6.2): the selected tab's
/// checkout's roots, grouped by top folder, each a chip — its class band,
/// workspace, backend, version — and what the other worktrees say of it;
/// its modules and who calls them; examples and Terragrunt folded.
package struct TerraformPanelView: View {
    @ObservedObject package var panel: TerraformPanelModel
    @ObservedObject package var settings: Settings
    @ObservedObject package var theme: ChromeTheme
    package let group: TabGroup?
    package let actions: TerraformPanelActions
    @State private var showModules = true
    @State private var showExamples = false

    package init(panel: TerraformPanelModel, settings: Settings, theme: ChromeTheme, group: TabGroup?, actions: TerraformPanelActions) {
        self._panel = ObservedObject(wrappedValue: panel)
        self._settings = ObservedObject(wrappedValue: settings)
        self._theme = ObservedObject(wrappedValue: theme)
        self.group = group
        self.actions = actions
    }

    package static let production = KubernetesPageView.production
    package static let remote = Color(red: 0.85, green: 0.55, blue: 0.1)

    package var body: some View {
        VStack(spacing: 0) {
            PanelHeader(title: "Terraform", group: group, theme: theme, help: panel.checkout?.path) {
                PanelHeaderButton(symbol: "arrow.clockwise", help: "Read the roots again", action: { panel.refresh() }, theme: theme)
            }
            ForEach(SettingsMarks.keys.compactMap { settings.marksNotRead[$0] }, id: \.self) { line in
                Text(verbatim: "\(line). \(SettingsMarks.consequence)").font(ChromeText.supporting.font()).foregroundStyle(theme.orangeText)
                    .fixedSize(horizontal: false, vertical: true).frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 12).padding(.vertical, 4)
                    .accessibilityIdentifier("terraform.panel.marksNotRead")
            }
            if !settings.bool("terraform.enabled") {
                note("Terraform is off in Settings.")
            } else if panel.checkout == nil {
                note("No checkout here: a tab in a repository shows its Terraform roots.")
                OpenFolderButton(theme: theme, identifier: "terraform.openFolder", action: actions.openFolder)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 12).padding(.top, 8)
            } else {
                switch panel.state {
                case .notGit:
                    note("Not a repository's top folder: Overterm looks for roots only in one — never in your home folder or /.")
                    OpenFolderButton(theme: theme, identifier: "terraform.openFolder", action: actions.openFolder)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 12).padding(.top, 8)
                case .idle, .reading:
                    ProgressView().controlSize(.small).frame(maxWidth: .infinity).padding(.top, 12)
                case .read:
                    content
                }
            }
            Spacer(minLength: 0)
        }
        .frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
        .clipped()
        // A container: its identifier its own, never laid over each element
        // inside it (the Open Folder… button lost `terraform.openFolder` so).
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("terraform.panel")
        // A root's settings form, over the window: the rail is too narrow for it.
        .sheet(
            isPresented: Binding(get: { panel.rootSettingsDraft != nil }, set: { if !$0, panel.rootSettingsDraft != nil { panel.closeRootSettings() } })
        ) {
            TerraformRootSettingsSheetView(panel: panel, theme: theme)
        }
    }

    /// A Terragrunt folder: its path and what it is; a unit's one verb,
    /// Terminal in This Unit (TF-G7) — Overterm runs no terragrunt, so
    /// the rest is typed there (units as roots: stage 3).
    private func terragruntRow(_ folder: TerraformRootFolder) -> some View {
        let unit = panel.checkout.flatMap { folder.unitFolder(in: $0) }
        let name = folder.path.isEmpty ? "." : folder.path
        return VStack(alignment: .leading, spacing: 2) {
            Text(verbatim: name).font(.system(size: ChromeMetrics.text(11.5), design: .monospaced))
                .foregroundStyle(theme.text)
            Text(unit != nil ? "Terragrunt unit: run it with terragrunt in a terminal" : "Terragrunt's configuration")
                .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
            if let unit {
                Button {
                    actions.openUnitTerminal(unit, name)
                } label: {
                    Label("Terminal in This Unit", systemImage: "terminal").font(.system(size: ChromeMetrics.text(11)))
                        .padding(.horizontal, 7).frame(height: ChromeMetrics.row(22))
                        .background(RoundedRectangle(cornerRadius: 5).fill(theme.iconBg))
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.text)
                .help("A shell tab in \(name): terragrunt there is your own, with your credentials" as String)
                .accessibilityIdentifier("terraform.panel.unitTerminal.\(folder.path)")
                .padding(.top, 3)
            }
        }
        .padding(.horizontal, 12).padding(.vertical, 3)
        .contextMenu {
            if let unit { Button("Terminal in This Unit") { actions.openUnitTerminal(unit, name) } }
            Button("Copy Path") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString((panel.checkout.map { folder.path.isEmpty ? $0 : $0.appendingPathComponent(folder.path) })?.path ?? folder.path, forType: .string)
            }
        }
    }

    /// The version every root (that says one) runs, when they agree.
    package static func commonVersion(_ roots: [TerraformRootCard]) -> String? {
        let versions = Set(roots.compactMap(\.version))
        return versions.count == 1 ? versions.first : nil
    }

    private var content: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                ForEach(panel.inherited.notes, id: \.self) { line in
                    Text(verbatim: line).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.orangeText)
                        .fixedSize(horizontal: false, vertical: true).padding(.horizontal, 12).padding(.vertical, 3)
                        .accessibilityIdentifier("terraform.panel.inherited")
                }
                if panel.roots.isEmpty && panel.modules.isEmpty && panel.terragrunt.isEmpty {
                    quiet("No Terraform roots in this checkout.")
                }
                // What every card shared, said once: the checkout's branch @
                // commit (6.2: shown, never a signal) and the version they run.
                let common = Self.commonVersion(panel.roots)
                if panel.branchLabel != nil || common != nil {
                    Text(verbatim: [panel.branchLabel, common.map { "tf \($0)" }].compactMap { $0 }.joined(separator: " · "))
                        .font(.system(size: ChromeMetrics.text(10.5), design: .monospaced)).foregroundStyle(theme.text3)
                        .lineLimit(1).truncationMode(.middle)
                        .help("The checkout's branch and commit: the branch names the work, not where it goes — never a production signal")
                        .padding(.horizontal, 12).padding(.top, 4)
                        .accessibilityIdentifier("terraform.panel.branch")
                }
                ForEach(groups, id: \.name) { group in
                    section(group.name)
                    ForEach(group.roots) { card in RootRow(card: card, panel: panel, theme: theme, actions: actions, commonVersion: common) }
                }
                if !panel.modules.isEmpty {
                    fold("Modules", count: panel.modules.count, open: $showModules)
                    if showModules {
                        ForEach(panel.modules) { module in moduleRow(module) }
                    }
                }
                if !panel.terragrunt.isEmpty {
                    section("Terragrunt")
                    ForEach(panel.terragrunt) { folder in terragruntRow(folder) }
                }
                if !panel.examples.isEmpty {
                    fold("Examples and tests", count: panel.examples.count, open: $showExamples)
                    if showExamples {
                        ForEach(panel.examples) { folder in
                            Text(verbatim: folder.path).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text2)
                                .padding(.horizontal, 12).padding(.vertical, 2)
                        }
                    }
                }
                if panel.capped {
                    quiet("More files than Overterm lists (20,000): some roots may be missing.")
                }
                Text("Overterm checks what it runs. What you or an agent type in a terminal is your own terraform, with your credentials.")
                    .font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3).fixedSize(horizontal: false, vertical: true)
                    .padding(.horizontal, 12).padding(.top, 12)
            }
            .padding(.bottom, 8)
        }
    }

    /// Roots by their top folder: `envs/dev` and `envs/prod` under `envs`.
    private var groups: [(name: String, roots: [TerraformRootCard])] {
        var order: [String] = []
        var byName: [String: [TerraformRootCard]] = [:]
        for card in panel.roots {
            let top = card.path.split(separator: "/").first.map(String.init) ?? "."
            let name = card.path.contains("/") ? top : "."
            if byName[name] == nil { order.append(name) }
            byName[name, default: []].append(card)
        }
        return order.map { (name: $0 == "." ? "Roots" : $0, roots: byName[$0] ?? []) }
    }

    private func moduleRow(_ module: TerraformModuleRow) -> some View {
        HStack(spacing: 6) {
            Text(verbatim: module.path).font(.system(size: ChromeMetrics.text(11.5), design: .monospaced)).foregroundStyle(theme.text)
                .lineLimit(1).truncationMode(.middle)
            if module.touched { changedDot }
            Spacer(minLength: 4)
            Text(verbatim: module.callers.count == 1 ? "1 root" : "\(module.callers.count) roots")
                .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
        }
        .padding(.horizontal, 12).padding(.vertical, 3)
        .help(module.callers.isEmpty ? "No root here calls it" : "Called by " + module.callers.joined(separator: ", "))
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("terraform.panel.module.\(module.path)")
    }

    private var changedDot: some View {
        Circle().fill(theme.accentText).frame(width: 6, height: 6).help("Changed in this checkout")
    }

    private func section(_ title: String) -> some View {
        Text(verbatim: title).font(.system(size: ChromeMetrics.text(10.5), weight: .semibold)).textCase(.uppercase).foregroundStyle(theme.text3)
            .padding(.horizontal, 12).padding(.top, 10).padding(.bottom, 3)
    }

    private func fold(_ title: String, count: Int, open: Binding<Bool>) -> some View {
        Button {
            open.wrappedValue.toggle()
        } label: {
            HStack(spacing: 4) {
                Image(systemName: open.wrappedValue ? "chevron.down" : "chevron.right").font(.system(size: ChromeMetrics.text(9)))
                Text(verbatim: "\(title) (\(count))").font(.system(size: ChromeMetrics.text(10.5), weight: .semibold)).textCase(.uppercase)
            }
            .foregroundStyle(theme.text3)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .padding(.horizontal, 12).padding(.top, 10).padding(.bottom, 3)
    }

    private func note(_ text: String) -> some View {
        Text(text).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2).fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 12).padding(.top, 8)
    }

    private func quiet(_ text: String) -> some View {
        Text(text).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text3).fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 12).padding(.vertical, 4)
    }

    package static func color(_ rootClass: TerraformClass, theme: ChromeTheme) -> Color {
        switch rootClass {
        case .production: production
        case .remote: remote
        case .local: theme.text3
        }
    }
}

/// One root's chip (6.2): the class band, its name and class, the
/// workspace, the backend, the version — red on production.
private struct RootRow: View {
    let card: TerraformRootCard
    @ObservedObject var panel: TerraformPanelModel
    @ObservedObject var registry = TerraformRunRegistry.shared
    @ObservedObject var setup = TerraformWorktreeSetup.shared
    @ObservedObject var scans = TerraformScanResults.shared
    @ObservedObject var theme: ChromeTheme
    let actions: TerraformPanelActions
    /// The version most roots run: shown in the panel's top line, not on each card.
    var commonVersion: String?

    private var selected: Bool { panel.selectedPath == card.path }
    private var color: Color { TerraformPanelView.color(card.rootClass, theme: theme) }

    var body: some View {
        HStack(alignment: .top, spacing: 0) {
            Rectangle().fill(color).frame(width: 3)
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 6) {
                    Text(verbatim: card.name).font(.system(size: ChromeMetrics.text(12), weight: .semibold, design: .monospaced))
                        .foregroundStyle(theme.text).lineLimit(1).truncationMode(.middle).layoutPriority(1)
                    if card.touched { Circle().fill(theme.accentText).frame(width: 6, height: 6).help("Changed in this checkout") }
                    Spacer(minLength: 4)
                    classPill
                }
                HStack(spacing: 6) {
                    let reading = panel.workspaceReading.contains(card.path)
                    Button {
                        actions.chooseWorkspace(card)
                    } label: {
                        // The name alone: "workspace " cut it to "workspac…" in a rail's width.
                        HStack(spacing: 3) {
                            Text(verbatim: card.workspace)
                            // Waiting for `workspace list` (TF-U12): up to a minute on a remote backend.
                            if reading { ProgressView().controlSize(.mini).scaleEffect(0.7).frame(width: 10, height: 10) } else { Text(verbatim: "▾") }
                        }
                        .font(.system(size: ChromeMetrics.text(10.5), design: .monospaced))
                        .padding(.horizontal, 5).frame(height: 17)
                        .background(RoundedRectangle(cornerRadius: 4).fill(theme.rowSel))
                        .background(TerraformWorkspaceAnchor(panel: panel, path: card.path))
                        .foregroundStyle(theme.text2)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .help(
                        reading
                            ? "Reading this root's workspaces (terraform workspace list)…"
                            : "Select a workspace: it writes \(card.name)/.terraform/environment, which every terminal there follows" as String
                    )
                    .accessibilityIdentifier("terraform.panel.workspace.\(card.path)")
                    // A local state file that isn't there yet is said so: the
                    // path alone read as if there were a state.
                    // Said once: "no state in this worktree" below says it louder.
                    let noState = card.facts.backend.type == "local" && !card.facts.localStateExists && card.stateElsewhere == nil
                    Text(verbatim: card.backendSummary + (noState ? " · no state yet" : ""))
                        .font(.system(size: ChromeMetrics.text(10.5), design: .monospaced)).foregroundStyle(theme.text2)
                        .lineLimit(2).truncationMode(.middle)
                        .help(card.backendSummary)
                }
                notes
                if selected { detail }
            }
            .padding(.leading, 9).padding(.trailing, 10).padding(.vertical, 6)
        }
        .background(selected ? theme.rowSel : Color.clear)
        // Where the keyboard stands (TF-U1).
        .overlay(RoundedRectangle(cornerRadius: 3).stroke(theme.accentText.opacity(panel.keyPath == card.path ? 0.8 : 0), lineWidth: 1.5))
        .contentShape(Rectangle())
        .onTapGesture {
            panel.keyPath = card.path
            panel.selectedPath = selected ? nil : card.path
            panel.takeKeyboard()
        }
        .contextMenu { menu }
        .background { if panel.keyPath == card.path { RowMenuAnchor(panel.keyAnchor) } }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text(verbatim: "\(card.name), \(card.rootClass.title)"))
        .accessibilityIdentifier("terraform.panel.root.\(card.path)")
    }

    private var classPill: some View {
        Text(verbatim: card.rootClass.title.uppercased())
            .font(.system(size: ChromeMetrics.text(9.5), weight: .bold))
            .foregroundStyle(card.rootClass == .local ? theme.text2 : Color.white)
            .padding(.horizontal, 5).frame(height: 16)
            .background(RoundedRectangle(cornerRadius: 4).fill(card.rootClass == .local ? theme.rowSel : color))
            .help(card.rootClass.title + ": " + card.verdict.reason)
            .accessibilityIdentifier("terraform.panel.class.\(card.path)")
    }

    @ViewBuilder private var notes: some View {
        if let elsewhere = card.stateElsewhere {
            line("No state in this worktree: the state is in \(elsewhere)'s checkout. A plan here would create everything again.", TerraformPanelView.production)
                .accessibilityIdentifier("terraform.panel.noState.\(card.path)")
        }
        if let drift = TerraformLockDrift.summary(card.lockDrift) {
            line("Lock file: " + drift, theme.orangeText).accessibilityIdentifier("terraform.panel.lockDrift.\(card.path)")
        }
        // What New Task did here (stage 2b).
        if let made = setup.root(panel.checkout, path: card.path) {
            ForEach(made.notes, id: \.self) { note in line(note, theme.orangeText) }
            line(made.preparation.words, made.preparation.isProblem ? theme.orangeText : theme.text3)
                .accessibilityIdentifier("terraform.panel.newWorktree.\(card.path)")
        }
        if !card.sharedWith.isEmpty {
            // Only main is compared: an apply here changes what main deploys.
            line("Same state as " + card.sharedWith.joined(separator: ", ") + ": an apply here changes what it deploys.", theme.text3)
                .accessibilityIdentifier("terraform.panel.shared.\(card.path)")
        }
        // An apply going here — this session's, or one followed again after
        // a quit — reachable whatever the slot shows: its progress and Stop.
        ForEach(registry.applies.filter { $0.isGoing && $0.marker.root == card.path && $0.marker.checkout == (panel.checkout ?? card.folder).standardizedFileURL.path }) {
            apply in
            TerraformGoingApplyButton(apply: apply, theme: theme, words: "applying", show: actions.showApply)
                .accessibilityIdentifier("terraform.panel.apply.\(card.path)")
        }
        if let run = TerraformRunRegistry.shared.latest(checkout: panel.checkout ?? card.folder, root: card.path), let plan = run.plan {
            Button {
                actions.showPlan(run)
            } label: {
                Text(verbatim: "last plan \(plan.counts.bar) · \(run.age())").font(.system(size: ChromeMetrics.text(10.5), design: .monospaced))
                    .foregroundStyle(run.staleReason(.shared) == nil ? theme.text2 : theme.orangeText)
            }
            .buttonStyle(.plain)
            .help(run.staleReason(.shared) ?? plan.counts.sentence)
            .accessibilityIdentifier("terraform.panel.lastPlan.\(card.path)")
        }
        TerraformRootChecksView(
            card: card, checkout: panel.checkout ?? card.folder, registry: registry, tests: .shared, theme: theme, showPlan: actions.showPlan,
            showTest: actions.showTest)
        let varFiles = TerraformRootStore.shared.varFiles(checkout: panel.checkout ?? card.folder, root: card.path)
        if !varFiles.isEmpty {
            Button {
                actions.chooseVarFiles(card)
            } label: {
                line("var files: " + varFiles.joined(separator: ", "), theme.text3)
            }
            .buttonStyle(.plain)
            .help("Var Files…: change or clear what its plans use")
            .accessibilityIdentifier("terraform.panel.varFiles.\(card.path)")
        }
        if let scan = scans.latest(checkout: panel.checkout ?? card.folder, root: card.path) {
            TerraformLintLineView(scan: scan, theme: theme).accessibilityIdentifier("terraform.panel.lint.\(card.path)")
        }
        if let folder = TerraformEditorModel.shared.existingFolder(at: card.folder) {
            TerraformValidateLineView(folder: folder, theme: theme, open: actions.openFileAt)
                .accessibilityIdentifier("terraform.panel.validated.\(card.path)")
        }
        if let sign = card.facts.openTofu {
            // Overterm's runs are terraform's: said, Plan and Init off (TF-G8).
            line(TerraformOpenTofu.line(sign, binary: TerraformRootCard.configuredBinary), theme.orangeText)
                .accessibilityIdentifier("terraform.panel.openTofu.\(card.path)")
        }
        if card.backendChanged {
            line("The backend changed since init: init it in a terminal, with -migrate-state or -reconfigure as you mean it.", theme.orangeText)
            typeButton(TerraformTerminalLine.migrateState).accessibilityIdentifier("terraform.panel.typeMigrate.\(card.path)")
        }
        if card.facts.needsInit {
            line(
                "Needs init: \(card.facts.unlocked.joined(separator: ", ")) \(card.facts.unlocked.count == 1 ? "isn't" : "aren't") in its lock file — Overterm's Init leaves the lock file as it is: Add Missing Providers… locks \(card.facts.unlocked.count == 1 ? "it" : "them"), asked first, or init it in a terminal.",
                theme.orangeText
            )
            .accessibilityIdentifier("terraform.panel.needsInit.\(card.path)")
            HStack(spacing: 10) {
                if card.facts.openTofu == nil {
                    Button {
                        actions.writeLockFile(card, .addMissing)
                    } label: {
                        Label("Add Missing Providers…", systemImage: "lock.rotation").font(.system(size: ChromeMetrics.text(10.5)))
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(theme.accentText)
                    .disabled(setup.isInitializing(card.folder))
                    .help("terraform init without -lockfile=readonly: what it fetches shown first; the lock file's diff in the changes pane")
                    .accessibilityIdentifier("terraform.panel.addMissing.\(card.path)")
                }
                typeButton(TerraformTerminalLine.initialize).accessibilityIdentifier("terraform.panel.typeInit.\(card.path)")
            }
        } else if card.facts.neverInitialised {
            line("Not initialised here yet: Init… fetches its providers.", theme.text3).accessibilityIdentifier("terraform.panel.notInitialised.\(card.path)")
        }
        HStack(spacing: 6) {
            // The version once, in the panel's top line; here only when it differs.
            if let version = card.version, card.versionMismatch != nil || version != commonVersion {
                Text(verbatim: card.versionMismatch ?? "tf \(version)").font(.system(size: ChromeMetrics.text(10), design: .monospaced))
                    .foregroundStyle(card.versionMismatch == nil ? theme.text3 : theme.orangeText)
                    .accessibilityIdentifier("terraform.panel.version.\(card.path)")
            }
            if card.workspaceClasses.count > 1 {
                Text(verbatim: "workspaces: " + card.workspaceClasses.keys.sorted().joined(separator: ", "))
                    .font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3).lineLimit(1).truncationMode(.tail)
            }
        }
    }

    /// Why Init… is greyed: its init keeps the lock file, which lacks these.
    static func initRefusal(_ card: TerraformRootCard) -> String {
        "Overterm's init keeps the lock file (-lockfile=readonly), which lacks \(card.facts.unlocked.joined(separator: ", ")): init it in a terminal"
    }

    /// The line a sentence above means, typed in a terminal in the root (TF-U2).
    private func typeButton(_ text: String) -> some View {
        Button {
            actions.typeInTerminal(card, text)
        } label: {
            Label(TerraformTerminalLine.title(text), systemImage: "terminal").font(.system(size: ChromeMetrics.text(10.5)))
        }
        .buttonStyle(.plain)
        .foregroundStyle(theme.accentText)
        .help(TerraformTerminalLine.help)
    }

    private func line(_ text: String, _ color: Color) -> some View {
        Text(verbatim: text).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(color).fixedSize(horizontal: false, vertical: true)
    }

    private var detail: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(verbatim: "\(card.rootClass.title): \(card.verdict.reason)").font(.system(size: ChromeMetrics.text(10.5)))
                .foregroundStyle(card.isProduction ? TerraformPanelView.production : theme.text2).fixedSize(horizontal: false, vertical: true)
            ForEach(card.workspaceClasses.keys.sorted().filter { $0 != card.workspace }, id: \.self) { workspace in
                Text(verbatim: "workspace \(workspace): \(card.workspaceClasses[workspace]?.title ?? "")").font(.system(size: ChromeMetrics.text(10)))
                    .foregroundStyle(card.workspaceClasses[workspace] == .production ? TerraformPanelView.production : theme.text3)
            }
            if !card.modules.isEmpty {
                Text(verbatim: "calls " + card.modules.joined(separator: ", ")).font(.system(size: ChromeMetrics.text(10), design: .monospaced))
                    .foregroundStyle(theme.text3).fixedSize(horizontal: false, vertical: true)
            }
            HStack(spacing: 6) {
                button("Plan", "play.circle") { actions.plan(card) }
                    .disabled(openTofu != nil)
                    .help(openTofu ?? "Plan: shown in the right slot")
                    .accessibilityIdentifier("terraform.panel.plan")
                button("Init…", "arrow.down.circle") { actions.initialize(card) }
                    // Its init keeps the lock file (-lockfile=readonly): a provider not in it is refused (TF-U3).
                    .disabled(card.facts.needsInit || openTofu != nil)
                    .help(openTofu ?? (card.facts.needsInit ? Self.initRefusal(card) : "Init: what it fetches shown first"))
                    .accessibilityIdentifier("terraform.panel.init")
                button("State", "list.bullet.rectangle") { actions.showState(card) }
                    .accessibilityIdentifier("terraform.panel.state")
            }
            .disabled(setup.isInitializing(card.folder))
            HStack(spacing: 6) {
                // The lock file written (TF-G5): asked every time, what is fetched shown first.
                button("Upgrade Providers…", "arrow.up.circle") { actions.writeLockFile(card, .upgrade) }
                    .disabled(card.facts.openTofu != nil)
                    .help(
                        card.facts.openTofu.map { TerraformProviderUpgrade.refusal(agent: nil, openTofu: $0) ?? "" }
                            ?? "terraform init -upgrade: rewrites .terraform.lock.hcl, asked first; each provider's change said, the diff in the changes pane"
                    )
                    .accessibilityIdentifier("terraform.panel.upgradeProviders")
            }
            // New Task's init writes this root's .terraform now.
            .disabled(setup.isInitializing(card.folder))
            if let hcp = TerraformHCPLink.url(for: card) {
                // Overterm plans none of its runs: they happen in HCP (TF-G6).
                button(TerraformHCPLink.title, "arrow.up.right.square") { actions.openURL(hcp) }
                    .help(hcp.absoluteString)
                    .accessibilityIdentifier("terraform.panel.hcp.\(card.path)")
            }
            HStack(spacing: 6) {
                button("Terminal in This Root", "terminal") { actions.openTerminal(card) }
                    .accessibilityIdentifier("terraform.panel.terminal")
                button("Validate", "checkmark.seal") { actions.validate(card) }
                    .accessibilityIdentifier("terraform.panel.validate")
                button("Lint", "checklist") { actions.lint(card) }
                    .disabled(scans.latest(checkout: panel.checkout ?? card.folder, root: card.path)?.isGoing == true)
                    .help(TerraformLintSection.help)
                    .accessibilityIdentifier("terraform.panel.lintButton")
            }
            HStack(spacing: 6) {
                button("Check Drift", "arrow.triangle.2.circlepath") { actions.checkDrift(card) }
                    .disabled(openTofu != nil)
                    .accessibilityIdentifier("terraform.panel.drift")
                button("Test", "checkmark.circle") { actions.test(card) }
                    .accessibilityIdentifier("terraform.panel.test")
                // As the context menu has it: a destroy is planned (and asked) like any plan.
                button("Plan Destroy…", "trash.circle") { actions.planDestroy(card) }
                    .disabled(openTofu != nil)
                    .accessibilityIdentifier("terraform.panel.planDestroy")
            }
            .disabled(setup.isInitializing(card.folder))
            // Its terraform.roots entry in a form, not only as JSON (SET-U9).
            button("Root Settings…", "slider.horizontal.3") { actions.rootSettings(card) }
                .help("The name it is shown by, a class set by hand, and whether plans may be applied here — written to settings.json")
                .accessibilityIdentifier("terraform.panel.rootSettings")
            if !(TerraformRootSettings.entry(for: card.path, in: Settings.shared.terraformRoots)?.writable ?? true) {
                Text(verbatim: "Plan only: terraform.roots sets this root's writable to false.")
                    .font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3).fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("terraform.panel.planOnly")
            } else if card.isProduction {
                Text(verbatim: "Production: each apply asks for the root's name.")
                    .font(.system(size: ChromeMetrics.text(10))).foregroundStyle(TerraformPanelView.production)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("terraform.panel.productionAsks")
            }
        }
        .padding(.top, 3)
    }

    /// Why Plan and Init are off: an OpenTofu root (TF-G8), or nil.
    private var openTofu: String? { card.openTofuRefusal }

    private func button(_ title: String, _ symbol: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label(title, systemImage: symbol).font(.system(size: ChromeMetrics.text(11)))
                .padding(.horizontal, 7).frame(height: ChromeMetrics.row(22))
                .background(RoundedRectangle(cornerRadius: 5).fill(theme.iconBg))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(theme.text)
    }

    private var menu: some View {
        RowMenuEntries(TerraformRootMenu.entries(card, actions: actions, initializing: setup.isInitializing(card.folder)))
    }
}

/// A root card's menu, one list: the right click's and the keyboard's `m`
/// (docs/vocabulary.md, rule 16). Greyed while New Task's init writes the
/// root's .terraform, and where OpenTofu's files refuse a verb.
package enum TerraformRootMenu {
    @MainActor package static func entries(_ card: TerraformRootCard, actions: TerraformPanelActions, initializing: Bool) -> [RowMenuEntry] {
        let openTofu = card.openTofuRefusal
        func item(_ title: String, greyed: Bool = false, _ action: @escaping @MainActor () -> Void) -> RowMenuEntry {
            greyed ? .unavailable(title) : .item(title, action: action)
        }
        let runs = initializing || openTofu != nil
        var entries: [RowMenuEntry] = [
            item("Plan", greyed: runs) { actions.plan(card) },
            item("Plan Destroy…", greyed: runs) { actions.planDestroy(card) },
            item("Init…", greyed: runs) { actions.initialize(card) },
            // The lock file written, asked every time (TF-G5).
            item("Upgrade Providers…", greyed: runs || card.facts.openTofu != nil) { actions.writeLockFile(card, .upgrade) },
        ]
        if card.facts.needsInit {
            entries.append(item("Add Missing Providers…", greyed: runs || card.facts.openTofu != nil) { actions.writeLockFile(card, .addMissing) })
        }
        entries += [
            .item("Select Workspace…") { actions.chooseWorkspace(card) },
            .item("Var Files…") { actions.chooseVarFiles(card) },
            item("State and Outputs", greyed: initializing) { actions.showState(card) },
            item("Check Drift", greyed: initializing || openTofu != nil) { actions.checkDrift(card) },
            item("Test", greyed: initializing) { actions.test(card) },
            // terraform query's list blocks → import blocks, on a press (TF-N5).
            item("Find Resources to Import…", greyed: initializing || openTofu != nil) { actions.query(card) },
            .divider,
            .item("Terminal in This Root") { actions.openTerminal(card) },
            .item("Validate") { actions.validate(card) },
            .item("Root Settings…") { actions.rootSettings(card) },
            .item("Lint") { actions.lint(card) },
        ]
        let main = card.folder.appendingPathComponent("main.tf")
        if FileManager.default.fileExists(atPath: main.path) { entries.append(.item("Open main.tf") { actions.openFile(main) }) }
        entries.append(
            .item("Copy Path") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(card.folder.path, forType: .string)
            })
        return entries
    }
}

/// An apply that is going, as a button that shows it in the slot (4.7):
/// the panel's card, and the slot's list when it shows something else.
/// It observes its apply, so it goes once the apply ends.
package struct TerraformGoingApplyButton: View {
    @ObservedObject package var apply: TerraformApplyRun
    @ObservedObject package var theme: ChromeTheme
    /// "applying", or the root's name and worktree for the slot's list.
    package let words: String
    package let show: (TerraformApplyRun) -> Void

    package var body: some View {
        if apply.isGoing {
            Button {
                show(apply)
            } label: {
                HStack(spacing: 4) {
                    Image(systemName: "play.circle.fill").font(.system(size: ChromeMetrics.text(10)))
                    Text(verbatim: "\(words) · \(apply.progressText()) — Show")
                        .font(.system(size: ChromeMetrics.text(10.5), weight: .semibold, design: .monospaced)).lineLimit(1).truncationMode(.middle)
                }
                .foregroundStyle(apply.marker.rootClass == TerraformClass.production.rawValue ? TerraformPanelView.production : theme.orangeText)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help("Show this apply's progress, with Stop")
        }
    }
}

/// A root's last Lint on its card (TF-N2): what it found, each scanner's
/// word, a failure said.
struct TerraformLintLineView: View {
    @ObservedObject var scan: TerraformScan
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(verbatim: "lint: " + scan.line + (scan.isGoing ? "" : " · " + TerraformPlanPaneModel.age(since: scan.finished ?? scan.started)))
                .font(.system(size: ChromeMetrics.text(10.5)))
                .foregroundStyle(scan.findings.contains { $0.severity == .error } ? theme.orangeText : theme.text2)
                .fixedSize(horizontal: false, vertical: true)
            ForEach(scan.failures, id: \.self) { failure in
                Text(verbatim: failure).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.orangeText).fixedSize(horizontal: false, vertical: true)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

/// A view held weakly: a chip's, gone when its card is.
package struct TerraformWeakView {
    package weak var view: NSView?
}

/// Behind a card's workspace chip: the view its menu opens under.
package struct TerraformWorkspaceAnchor: NSViewRepresentable {
    package let panel: TerraformPanelModel
    package let path: String

    package init(panel: TerraformPanelModel, path: String) {
        self.panel = panel
        self.path = path
    }

    package func makeNSView(context: Context) -> NSView { FlippedAnchorView() }

    package func updateNSView(_ view: NSView, context: Context) { panel.workspaceAnchors[path] = TerraformWeakView(view: view) }

    /// Flipped: the menu's top left at the chip's bottom left.
    package final class FlippedAnchorView: NSView {
        override package var isFlipped: Bool { true }
        override package func hitTest(_ point: NSPoint) -> NSView? { nil }
    }
}
