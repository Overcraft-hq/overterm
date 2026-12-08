import AppKit
import SwiftUI

/// What the plan view's buttons do, the window's way.
package struct TerraformPlanActions {
    package var planAgain: (TerraformPlanRun, TerraformCommands.LockWait) -> Void
    package var discard: (TerraformPlanRun) -> Void
    package var copySummary: (TerraformPlanRun) -> Void
    package var askWhy: (TerraformPlanRun) -> Void
    /// Ask Why on a failed apply: the apply's diagnostics and log (6.4).
    package var askWhyApply: (TerraformApplyRun) -> Void = { _ in }
    /// The pull request an ended apply's result may be posted to (TF-N8):
    /// its number, when its plan was made at that pull request's head.
    package var applyPullRequest: (TerraformApplyRun) -> Int? = { _ in nil }
    /// Post the Result to Pull Request… (TF-N8): the text shown, asked, posted.
    package var postApplyResult: (TerraformApplyRun) -> Void = { _ in }
    /// Plan Again after an apply, a reattached one's too.
    package var planAfterApply: (TerraformApplyRun) -> Void = { _ in }
    /// Show State after an apply went through (FLOW-U6): the root's state
    /// in the slot — read on the press, never by itself.
    package var stateAfterApply: (TerraformApplyRun) -> Void = { _ in }
    /// Verify (FLOW-N4): the state read beside the apply, its outputs'
    /// offers there; an offer pressed opens as the State view's does.
    package var verifyApply: (TerraformApplyRun) -> Void = { _ in }
    package var verifyOffer: (TerraformOutputLinks.Offer, TerraformState.Output, TerraformStateRead) -> Void = { _, _, _ in }
    /// An apply shown in the slot: its progress and Stop (4.7).
    package var showApply: (TerraformApplyRun) -> Void = { _ in }
    /// The root's var files chosen for its plans (Missing variables, 2.2).
    package var chooseVarFiles: (TerraformPlanRun, [String]) -> Void
    /// The inputs line's Var Files…: the root's list, as its card opens it.
    package var editVarFiles: (TerraformPlanRun) -> Void = { _ in }
    /// A file of the checkout at a line.
    package var open: (URL, Int?) -> Void
    package var close: () -> Void
    /// Apply… (6.4): the checks, the sheet, the detached apply.
    package var apply: (TerraformPlanRun) -> Void = { _ in }
    /// Stop (`.`): asked the second time.
    package var stopApply: (TerraformApplyRun) -> Void = { _ in }
    /// Plan again with a mode (2a): only this address, replacing it.
    package var planMode: (TerraformPlanRun, TerraformPlanMode) -> Void = { _, _ in }
    /// A `terraform test` run again, as it was asked (2d).
    package var testAgain: (TerraformTestRun) -> Void = { _ in }
    /// Force Unlock… (2e): the lock probed, the sheet, the root's name typed.
    package var forceUnlock: (TerraformPlanRun) -> Void = { _ in }
    /// A terminal in the run's root with a line typed, never run (TF-U2).
    package var typeInTerminal: (TerraformPlanRun, String) -> Void = { _, _ in }
    /// A page in the browser column: an HCP root's workspace (TF-G6).
    package var openURL: (URL) -> Void = { _ in }
    /// A `moved` or `removed` block written into the checkout's file
    /// (TF-N6): the file opened in the editor, one undoable edit, unsaved.
    package var writeBlock: (TerraformPlanRun, TerraformMovedBlocks.Insertion) -> Void = { _, _ in }
    /// The ticked results of a query as import blocks in the root's
    /// `imports.tf` (TF-N5): one undoable edit, unsaved; and a query again.
    package var writeImports: (TerraformQueryRun) -> Void = { _ in }
    package var queryAgain: (TerraformQueryRun) -> Void = { _ in }
    /// Lint (TF-N2): the installed scanners over the run's root, on a press.
    package var lint: (TerraformPlanRun) -> Void = { _ in }

    package init(
        planAgain: @escaping (TerraformPlanRun, TerraformCommands.LockWait) -> Void, discard: @escaping (TerraformPlanRun) -> Void, copySummary: @escaping (TerraformPlanRun) -> Void,
        askWhy: @escaping (TerraformPlanRun) -> Void, askWhyApply: @escaping (TerraformApplyRun) -> Void = { _ in }, planAfterApply: @escaping (TerraformApplyRun) -> Void = { _ in },
        showApply: @escaping (TerraformApplyRun) -> Void = { _ in }, chooseVarFiles: @escaping (TerraformPlanRun, [String]) -> Void, open: @escaping (URL, Int?) -> Void, close: @escaping () -> Void,
        apply: @escaping (TerraformPlanRun) -> Void = { _ in }, stopApply: @escaping (TerraformApplyRun) -> Void = { _ in },
        planMode: @escaping (TerraformPlanRun, TerraformPlanMode) -> Void = { _, _ in }, testAgain: @escaping (TerraformTestRun) -> Void = { _ in },
        forceUnlock: @escaping (TerraformPlanRun) -> Void = { _ in }, editVarFiles: @escaping (TerraformPlanRun) -> Void = { _ in },
        typeInTerminal: @escaping (TerraformPlanRun, String) -> Void = { _, _ in }, openURL: @escaping (URL) -> Void = { _ in },
        writeBlock: @escaping (TerraformPlanRun, TerraformMovedBlocks.Insertion) -> Void = { _, _ in },
        writeImports: @escaping (TerraformQueryRun) -> Void = { _ in }, queryAgain: @escaping (TerraformQueryRun) -> Void = { _ in }
    ) {
        self.writeBlock = writeBlock
        self.writeImports = writeImports
        self.queryAgain = queryAgain
        self.openURL = openURL
        self.typeInTerminal = typeInTerminal
        self.planAgain = planAgain
        self.discard = discard
        self.copySummary = copySummary
        self.askWhy = askWhy
        self.askWhyApply = askWhyApply
        self.planAfterApply = planAfterApply
        self.showApply = showApply
        self.chooseVarFiles = chooseVarFiles
        self.open = open
        self.close = close
        self.apply = apply
        self.stopApply = stopApply
        self.planMode = planMode
        self.testAgain = testAgain
        self.forceUnlock = forceUnlock
        self.editVarFiles = editVarFiles
    }
}

/// The plan in the right slot (analysis 6.3): the header — root, branch @
/// commit, age, the profile its environment used — and the counts bar;
/// what is stale, what its code runs, which inputs changed it; then the
/// rows: drift first, replace, delete, forget and actions red with their
/// cause chains, the same change ×N folded, moves and imports, data
/// sources folded. While it runs, its progress and log. Values only as
/// the masked model has them: a sensitive one is ••••••, never a value.
package struct TerraformPlanPaneView: View {
    @ObservedObject package var pane: TerraformPlanPaneModel
    @ObservedObject package var theme: ChromeTheme
    package let actions: TerraformPlanActions
    /// The state view's (2c).
    package var stateActions: TerraformStateActions?

    package init(pane: TerraformPlanPaneModel, theme: ChromeTheme, actions: TerraformPlanActions, stateActions: TerraformStateActions? = nil) {
        self._pane = ObservedObject(wrappedValue: pane)
        self._theme = ObservedObject(wrappedValue: theme)
        self.actions = actions
        self.stateActions = stateActions
    }

    package var body: some View {
        VStack(spacing: 0) {
            TerraformRunsMenuBar(pane: pane, registry: .shared, tests: .shared, unlocks: .shared, theme: theme)
            TerraformGoingApplies(registry: .shared, pane: pane, theme: theme, show: actions.showApply)
            if pane.showsRuns {
                TerraformRunsView(pane: pane, registry: .shared, tests: .shared, unlocks: .shared, theme: theme)
            } else if let test = pane.test {
                TerraformTestView(run: test, theme: theme, actions: actions)
            } else if let query = pane.query {
                TerraformQueryView(run: query, theme: theme, actions: actions)
            } else if let state = pane.state, let stateActions {
                TerraformStateView(read: state, theme: theme, actions: stateActions)
            } else if let apply = pane.apply {
                TerraformApplyView(apply: apply, pane: pane, theme: theme, actions: actions)
            } else if let run = pane.run {
                TerraformRunView(run: run, pane: pane, registry: .shared, theme: theme, actions: actions)
            } else {
                KeyHint(
                    "No plan yet: Plan a root from the Terraform panel (%@).", command: "terraform.show",
                    unbound: "No plan yet: Plan a root from the Terraform panel.", color: theme.text2, size: 12
                )
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("terraform.plan")
    }
}

/// The applies going that the slot doesn't show (4.7): each a button
/// to its progress and Stop — another plan shown over one, a second apply
/// found at launch. Nothing when none is.
private struct TerraformGoingApplies: View {
    @ObservedObject var registry: TerraformRunRegistry
    @ObservedObject var pane: TerraformPlanPaneModel
    @ObservedObject var theme: ChromeTheme
    let show: (TerraformApplyRun) -> Void

    var body: some View {
        let others = registry.applies.filter { $0 !== pane.apply && $0.isGoing }
        if !others.isEmpty {
            VStack(alignment: .leading, spacing: 2) {
                ForEach(others) { apply in
                    TerraformGoingApplyButton(apply: apply, theme: theme, words: "Apply · \(apply.marker.name) · \(apply.worktree)", show: show)
                }
            }
            .padding(.horizontal, 12).padding(.vertical, 3)
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("terraform.plan.goingApplies")
        }
    }
}

private struct TerraformRunView: View {
    @ObservedObject var run: TerraformPlanRun
    @ObservedObject var pane: TerraformPlanPaneModel
    @ObservedObject var registry: TerraformRunRegistry
    @ObservedObject var theme: ChromeTheme
    let actions: TerraformPlanActions
    @FocusState private var filterFocused: Bool
    /// The unchanged outputs unfolded (TF-G10).
    @State private var showsUnchangedOutputs = false

    private var red: Color { TerraformPanelView.production }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            Divider().opacity(0.4)
            switch run.phase {
            case .preparing, .waiting, .running:
                progress
            case .refused(let why):
                message(why, color: red).accessibilityIdentifier("terraform.plan.refused")
                if let line = TerraformTerminalLine.suggested(by: why) {
                    Button {
                        actions.typeInTerminal(run, line)
                    } label: {
                        Label(TerraformTerminalLine.title(line), systemImage: "terminal").font(.system(size: ChromeMetrics.text(11)))
                    }
                    .buttonStyle(.plain).foregroundStyle(theme.accentText).help(TerraformTerminalLine.help)
                    .padding(.horizontal, 12).padding(.bottom, 6)
                    .accessibilityIdentifier("terraform.plan.typeInTerminal")
                }
                if why == TerraformProcessCheck.remoteExecutionRefusal, let hcp = TerraformHCPLink.url(for: run.card) {
                    Button {
                        actions.openURL(hcp)
                    } label: {
                        Label(TerraformHCPLink.title, systemImage: "arrow.up.right.square").font(.system(size: ChromeMetrics.text(11)))
                    }
                    .buttonStyle(.plain).foregroundStyle(theme.accentText).help(hcp.absoluteString)
                    .padding(.horizontal, 12).padding(.bottom, 6)
                    .accessibilityIdentifier("terraform.plan.hcp")
                }
                log
            case .failed(let why):
                failure(why)
            case .stopped:
                message("Stopped.", color: theme.orangeText)
                log
            case .tooLarge(let why):
                message(why, color: theme.orangeText).accessibilityIdentifier("terraform.plan.tooLarge")
                log
            case .planned, .noChanges:
                if let changes = run.lockChanges {
                    // Each provider's change (TF-G5); the file itself is in the changes pane.
                    message(TerraformProviderUpgrade.sentence(changes), color: theme.text2).accessibilityIdentifier("terraform.plan.lockChanges")
                    log
                } else if run.kind == .initialize {
                    message("Init done.", color: theme.text2).accessibilityIdentifier("terraform.plan.initDone")
                    log
                } else {
                    planned
                }
            }
        }
    }

    // MARK: Header

    /// An init's header word: Init, or the lock file's write (TF-G5).
    static func initTitle(_ run: TerraformPlanRun) -> String {
        switch run.lockFileWrite {
        case .upgrade: "Upgrade providers · "
        case .addMissing: "Add missing providers · "
        case nil: "Init · "
        }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                if run.card.isProduction {
                    Text("PRODUCTION").font(.system(size: ChromeMetrics.text(9.5), weight: .bold)).foregroundStyle(Color.white)
                        .padding(.horizontal, 5).frame(height: 16).background(RoundedRectangle(cornerRadius: 4).fill(red))
                }
                Text(verbatim: (run.kind == .plan ? (run.mode.isDestroy ? "Destroy plan · " : run.mode.isRefreshOnly ? "Drift · " : "Plan · ") : Self.initTitle(run)) + run.card.name)
                    .font(.system(size: ChromeMetrics.text(12.5), weight: .semibold, design: .monospaced)).foregroundStyle(theme.text)
                    .lineLimit(1).truncationMode(.middle)
                Text(verbatim: headerDetail).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).lineLimit(1)
                    .truncationMode(.tail)
                Spacer(minLength: 4)
                if let plan = run.plan {
                    Text(verbatim: plan.counts.bar).font(.system(size: ChromeMetrics.text(11.5), weight: .semibold, design: .monospaced))
                        .foregroundStyle(theme.text).help(plan.counts.sentence)
                        .accessibilityIdentifier("terraform.plan.bar")
                }
                Button(action: actions.close) { Image(systemName: "xmark").font(.system(size: ChromeMetrics.text(10))) }
                    .buttonStyle(.plain).foregroundStyle(theme.text3).help("Close the pane")
            }
            HStack(spacing: 6) {
                if run.kind == .plan, !run.isGoing, run.record != nil {
                    let greyed = run.applyGreyed(registry, writable: TerraformRootSettings.entry(for: run.card.path, in: Settings.shared.terraformRoots)?.writable ?? true)
                    Button {
                        actions.apply(run)
                    } label: {
                        Label(applyTitle, systemImage: "play.fill").font(.system(size: ChromeMetrics.text(11), weight: .semibold))
                            .padding(.horizontal, 7).frame(height: ChromeMetrics.row(22))
                            .background(RoundedRectangle(cornerRadius: 5).fill(greyed == nil ? (run.card.isProduction ? red.opacity(0.85) : theme.accentText.opacity(0.85)) : theme.iconBg))
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(greyed == nil ? Color.white : theme.text3)
                    .disabled(greyed != nil)
                    .help(greyed ?? applyHelp)
                    .accessibilityIdentifier("terraform.plan.apply")
                    .accessibilityValue(Text(verbatim: greyed ?? "ready"))
                }
                if run.isGoing {
                    button("Stop", "stop.circle") { run.stop() }.accessibilityIdentifier("terraform.plan.stop")
                } else {
                    button(run.kind == .plan ? (run.mode.isRefreshOnly ? "Check Again" : "Plan Again") : "Init Again", "arrow.clockwise") {
                        actions.planAgain(run, .person)
                    }
                    .accessibilityIdentifier("terraform.plan.again")
                }
                if run.plan != nil {
                    button("Copy Summary", "doc.on.doc") { actions.copySummary(run) }.accessibilityIdentifier("terraform.plan.copy")
                }
                if run.plan != nil {
                    let others = registry.comparable(to: run)
                    if !others.isEmpty || pane.compared != nil {
                        Menu {
                            ForEach(others) { other in
                                Button(TerraformPlanPaneModel.name(other) + " · " + (other.plan?.counts.bar ?? "")) { pane.compare(with: other) }
                            }
                            if pane.compared != nil {
                                Divider()
                                Button("Stop Comparing") { pane.compare(with: nil) }
                            }
                        } label: {
                            Label(pane.compared == nil ? "Compare with…" : "Comparing", systemImage: "arrow.left.arrow.right").font(.system(size: ChromeMetrics.text(11)))
                        }
                        .menuStyle(.borderlessButton).fixedSize()
                        .help("This plan beside another plan of \(run.card.name) @\(run.workspace) — here or in another worktree: what appeared, went or changed" as String)
                        .accessibilityIdentifier("terraform.plan.compare")
                    }
                }
                if case .failed = run.phase { button("Ask Why", "sparkles") { actions.askWhy(run) } }
                if !run.isGoing { button("Discard", "trash") { actions.discard(run) }.accessibilityIdentifier("terraform.plan.discard") }
                Spacer(minLength: 0)
            }
            if run.mode.isRefreshOnly, run.plan != nil {
                // On a clock: its age moves, and past 30 minutes it says stale.
                TimelineView(.periodic(from: .now, by: 30)) { context in
                    let line = run.driftLine(registry, now: context.date)
                    Text(verbatim: line.text).font(.system(size: ChromeMetrics.text(11), weight: .semibold))
                        .foregroundStyle(line.drifted ? theme.orangeText : theme.text2).fixedSize(horizontal: false, vertical: true)
                        .accessibilityIdentifier("terraform.plan.drift")
                }
            } else if let label = run.mode.label {
                Text(verbatim: "A \(label) plan" + (run.mode.isDestroy ? ": its apply destroys everything listed." : "."))
                    .font(.system(size: ChromeMetrics.text(11), weight: .semibold)).foregroundStyle(run.mode.isDestroy ? red : theme.orangeText)
                    .fixedSize(horizontal: false, vertical: true).accessibilityIdentifier("terraform.plan.mode")
            }
            if let plan = run.plan, !plan.complete, !run.mode.isDestroy {
                Text(verbatim: run.card.isProduction ? "Partial: not applied on production — plan the whole root." : "Partial: only some of the root's changes.")
                    .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.orangeText)
            }
            TimelineView(.periodic(from: .now, by: 30)) { context in
                if let stale = run.staleReason(registry, now: context.date) {
                    Text(verbatim: stale).font(.system(size: ChromeMetrics.text(11), weight: .semibold)).foregroundStyle(red)
                        .fixedSize(horizontal: false, vertical: true).accessibilityIdentifier("terraform.plan.stale")
                }
            }
            if let plan = run.plan, !plan.hasPriorState, !run.mode.isRefreshOnly {
                Text(verbatim: "Creates everything: no state found" + (run.workspace == "default" ? "." : " in workspace \(run.workspace)."))
                    .font(.system(size: ChromeMetrics.text(11), weight: .semibold)).foregroundStyle(run.workspace == "default" ? theme.orangeText : red)
                    .accessibilityIdentifier("terraform.plan.noState")
            }
            if let plan = run.plan, plan.partlyUnderstood {
                Text(verbatim: "Partly understood: Overterm doesn't read \(plan.unknownKeys.joined(separator: ", ")) — apply it in a terminal.")
                    .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.orangeText).fixedSize(horizontal: false, vertical: true)
            }
            if !run.risks.isEmpty {
                Text(verbatim: "Its code: " + run.risks.prefix(6).map(\.said).joined(separator: "; "))
                    .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.orangeText).fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("terraform.plan.risks")
            }
            if let inputs = inputsLine {
                // The same list the root's card opens (TF-U4).
                Button {
                    actions.editVarFiles(run)
                } label: {
                    Text(verbatim: inputs).font(.system(size: ChromeMetrics.text(10.5), design: .monospaced)).foregroundStyle(theme.text3)
                        .lineLimit(2).truncationMode(.tail)
                }
                .buttonStyle(.plain)
                .help("Var Files…: the root's .tfvars its plans use")
                .accessibilityIdentifier("terraform.plan.inputs")
            }
        }
        .padding(.horizontal, 12).padding(.vertical, 8)
    }

    /// Apply's words: a refresh-only plan's accepts the drift (2d).
    private var applyTitle: String { run.mode.isDestroy ? "Destroy…" : run.mode.isRefreshOnly ? "Accept into State…" : "Apply…" }
    private var applyHelp: String {
        run.mode.isRefreshOnly
            ? "Write what the providers read into the state, and nothing else (⇧A): asked first" : "Apply this plan, and nothing else (⇧A): asked first"
    }

    private var headerDetail: String {
        var parts: [String] = ["workspace \(run.workspace)"]
        if let branch = run.branch { parts.append(branch) }
        parts.append(run.isGoing ? "running" : run.age())
        if let profile = run.profile { parts.append("AWS_PROFILE \(profile)") }
        if let region = run.region { parts.append(region) }
        if let agent = run.agent { parts.append("asked by \(agent)") }
        return "· " + parts.joined(separator: " · ")
    }

    /// The inputs that change a plan (2.2): the var files, auto-loaded or
    /// chosen, and the `TF_VAR_` names in its environment — never values.
    private var inputsLine: String? {
        var parts: [String] = []
        let files = run.autoVarFiles + run.varFiles
        if !files.isEmpty { parts.append("var files: " + files.joined(separator: ", ")) }
        if !run.variableNames.isEmpty { parts.append("TF_VAR_: " + run.variableNames.joined(separator: ", ")) }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    // MARK: Running

    private var progress: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                ProgressView().controlSize(.small)
                Text(verbatim: progressText).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2)
                    .accessibilityIdentifier("terraform.plan.progress")
            }
            .padding(.horizontal, 12).padding(.top, 8)
            log
        }
    }

    private var progressText: String {
        if case .waiting(let why) = run.phase { return why }
        if run.phase == .preparing { return "Checking the workspace…" }
        if run.lockFileWrite == .upgrade { return "Upgrading providers… \(Int(Date().timeIntervalSince(run.started))) s" }
        if run.kind == .initialize { return "Initialising… \(Int(Date().timeIntervalSince(run.started))) s" }
        return "Refreshed \(run.refreshed) · planned \(run.plannedChanges) · \(Int(Date().timeIntervalSince(run.started))) s"
    }

    /// Every line kept, filterable, the dropped ones said (TF-U8).
    private var log: some View {
        TerraformLogView(lines: run.log, dropped: run.logDropped, theme: theme, identifier: "terraform.plan.log")
            .padding(.vertical, 6)
    }

    private func message(_ text: String, color: Color) -> some View {
        Text(verbatim: text).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(color).fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 12).padding(.vertical, 8)
    }

    // MARK: Failed

    @ViewBuilder private func failure(_ why: String) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            if let lock = run.lock {
                VStack(alignment: .leading, spacing: 4) {
                    Text(verbatim: lock.said()).font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(red)
                        .accessibilityIdentifier("terraform.plan.lock")
                    if let note = run.lockNote {
                        Text(verbatim: note).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2)
                    }
                    Text(verbatim: "Lock ID \(lock.id)" + (lock.http ? " · an http backend" : "")).font(.system(size: ChromeMetrics.text(10.5), design: .monospaced))
                        .foregroundStyle(theme.text3).textSelection(.enabled)
                    HStack(spacing: 6) {
                        button("Wait for It", "hourglass") { actions.planAgain(run, .wait) }.accessibilityIdentifier("terraform.plan.wait")
                        button("Ask Why", "sparkles") { actions.askWhy(run) }
                        TerraformForceUnlockButton(run: run, theme: theme) { actions.forceUnlock(run) }
                    }
                    TerraformUnlockNoteView(run: run, theme: theme)
                }
            } else {
                Text(verbatim: why).font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(red)
                    .fixedSize(horizontal: false, vertical: true).accessibilityIdentifier("terraform.plan.failed")
            }
            if !run.missingVariables.isEmpty { missingVariables(run.offeredVarFiles) }
            ForEach(Array(run.diagnostics.prefix(20).enumerated()), id: \.offset) { _, diagnostic in
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: "\(diagnostic.severity == .error ? "Error" : "Warning"): \(diagnostic.summary)")
                        .font(.system(size: ChromeMetrics.text(11.5), weight: .semibold))
                        .foregroundStyle(diagnostic.severity == .error ? red : theme.orangeText)
                    if !diagnostic.detail.isEmpty {
                        Text(verbatim: diagnostic.detail).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    if let file = diagnostic.file {
                        Button {
                            actions.open(run.card.folder.appendingPathComponent(file), diagnostic.start?.line)
                        } label: {
                            Text(verbatim: "Open at \(file)" + (diagnostic.start.map { ":\($0.line)" } ?? ""))
                                .font(.system(size: ChromeMetrics.text(10.5), design: .monospaced))
                        }
                        .buttonStyle(.link)
                    }
                }
            }
        }
        .padding(.horizontal, 12).padding(.vertical, 8)
        Divider().opacity(0.4)
        log
    }

    /// The root's var files, offered when a variable has no value (2.2):
    /// read with the run, off the main thread — never in a body.
    private func missingVariables(_ files: [String]) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(verbatim: "No value for " + run.missingVariables.joined(separator: ", ") + (files.isEmpty ? ": give one in a .tfvars file of the root." : ". Plan with:"))
                .font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text)
            HStack(spacing: 6) {
                ForEach(files, id: \.self) { file in
                    button(file, "doc.text") { actions.chooseVarFiles(run, [file]) }.accessibilityIdentifier("terraform.plan.varFile.\(file)")
                }
            }
        }
    }

    // MARK: Planned

    private var planned: some View {
        VStack(alignment: .leading, spacing: 0) {
            filterBar
            Divider().opacity(0.4)
            if run.phase == .noChanges {
                message(
                    run.mode.isRefreshOnly ? "No drift: what the providers read matches the state." : "No changes: the infrastructure matches the configuration.",
                    color: theme.text2
                )
                .accessibilityIdentifier("terraform.plan.noChanges")
            }
            if pane.compared != nil {
                TerraformPlanDiffView(
                    pane: pane, theme: theme,
                    copy: { text in
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(text, forType: .string)
                    })
            } else {
                rowsList
            }
            Text("Masked by Terraform's sensitive marks and Overterm's rules: a value marked sensitive is never shown.")
                .font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3).padding(.horizontal, 12).padding(.vertical, 5)
        }
    }

    private var rowsList: some View {
        ScrollViewReader { scroller in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(pane.groups) { group in
                        if let title = group.title {
                            TerraformPlanGroupHeader(title: title, resources: group.resources, theme: theme).id("group." + group.id)
                        }
                        ForEach(group.rows) { row in
                            TerraformPlanRowView(
                                row: row, causes: pane.causes(row), expanded: pane.expanded.contains(row.id), selected: pane.selected == row.id,
                                usedBy: pane.expanded.contains(row.id) ? pane.usedBy(row) : nil,
                                block: pane.block(of: row.address), checkout: run.checkout,
                                rename: pane.rename(row), moved: pane.movedInsertion(row), removed: pane.removedInsertion(row), findings: pane.findings(row),
                                theme: theme, actions: actions,
                                plan: { mode in actions.planMode(run, mode) },
                                write: { insertion in actions.writeBlock(run, insertion) },
                                press: {
                                    pane.toggle(row)
                                    pane.takeKeyboard()
                                }
                            )
                            .equatable()
                            .id(row.id)
                        }
                    }
                    if let scan = pane.lint {
                        TerraformLintSection(scan: scan, pane: pane, checkout: run.checkout, theme: theme, open: actions.open)
                    }
                    outputs
                }
                .padding(.bottom, 10)
            }
            .background(
                TerraformPlanKeyCatcher(
                    request: pane.keyboard,
                    press: { code, characters in
                        guard let key = TerraformPlanPaneModel.key(keyCode: code, characters: characters) else { return false }
                        return pane.press(key, actions: actions)
                    },
                    copy: { pane.copyAddress() })
            )
            .onChange(of: pane.selected) { _, id in
                if let id { scroller.scrollTo(id) }
            }
        }
    }

    private var filterBar: some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack(spacing: 6) {
                TextField("Filter: address, type: module: provider: line:", text: $pane.filter).textFieldStyle(.roundedBorder)
                    .help(ResourceFilterWord.tooltip(TerraformPlanRows.Query.help, example: "aws_s3 type:aws_iam|aws_s3 module:root", syntax: "a|b either"))
                    .font(.system(size: ChromeMetrics.text(11)))
                    .frame(maxWidth: 300).accessibilityIdentifier("terraform.plan.filter")
                    .focused($filterFocused)
                    .onChange(of: pane.filterFocus) { _, _ in filterFocused = true }
                Spacer(minLength: 0)
                Menu {
                    ForEach(TerraformPlanRows.Grouping.allCases, id: \.self) { grouping in
                        Button {
                            pane.grouping = grouping
                        } label: {
                            if pane.grouping == grouping { Label(grouping.title, systemImage: "checkmark") } else { Text(verbatim: grouping.title) }
                        }
                    }
                } label: {
                    Text(verbatim: "Group: " + pane.grouping.title).font(.system(size: ChromeMetrics.text(10.5)))
                }
                .menuStyle(.borderlessButton).fixedSize()
                .help("Group the rows by section, module or resource type")
                .accessibilityIdentifier("terraform.plan.grouping")
                Button {
                    actions.lint(run)
                } label: {
                    Label("Lint", systemImage: "checklist").font(.system(size: ChromeMetrics.text(10.5)))
                }
                .buttonStyle(.plain).foregroundStyle(theme.accentText)
                .disabled(pane.lintGoing)
                .help(TerraformLintSection.help)
                .accessibilityIdentifier("terraform.plan.lint")
            }
            HStack(spacing: 6) {
                ForEach(TerraformPlanRows.Chip.allCases, id: \.self) { chip in
                    if chip == .drift { Divider().frame(height: 14) }
                    Button {
                        pane.toggle(chip)
                    } label: {
                        Text(verbatim: chip.rawValue).font(.system(size: ChromeMetrics.text(10.5)))
                            .padding(.horizontal, 7).frame(height: 20)
                            .background(RoundedRectangle(cornerRadius: 5).fill(pane.chips.contains(chip) ? theme.selected : theme.iconBg))
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain).foregroundStyle(theme.text)
                    .accessibilityIdentifier("terraform.plan.chip.\(chip.rawValue)")
                }
                Spacer(minLength: 0)
            }
        }
        .padding(.horizontal, 12).padding(.vertical, 6)
    }

    /// TF-G10: the changed outputs first, `before → after`; the rest folded.
    @ViewBuilder private var outputs: some View {
        if let plan = run.plan, !plan.outputs.isEmpty {
            let lines = TerraformPlanText.outputLines(plan.outputs)
            VStack(alignment: .leading, spacing: 2) {
                Text("OUTPUTS").font(.system(size: ChromeMetrics.text(10), weight: .semibold)).foregroundStyle(theme.text3)
                ForEach(lines.changed, id: \.name) { line in outputLine(line) }
                if !lines.unchanged.isEmpty {
                    Button {
                        showsUnchangedOutputs.toggle()
                    } label: {
                        Label {
                            Text(verbatim: "\(lines.unchanged.count) unchanged")
                        } icon: {
                            Image(systemName: showsUnchangedOutputs ? "chevron.down" : "chevron.right")
                        }
                        .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("terraform.plan.outputs.unchanged")
                    if showsUnchangedOutputs { ForEach(lines.unchanged, id: \.name) { line in outputLine(line) } }
                }
            }
            .padding(.horizontal, 12).padding(.top, 10)
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("terraform.plan.outputs")
        }
    }

    private func outputLine(_ line: TerraformPlanText.OutputLine) -> some View {
        Text(verbatim: "\(line.name)  \(line.text)")
            .font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(line.changes ? theme.text : theme.text2).lineLimit(1)
            .truncationMode(.tail)
            .accessibilityIdentifier("terraform.plan.output.\(line.name)")
    }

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
}

/// A group's header (TF-G9): the module or type, and how many resources.
private struct TerraformPlanGroupHeader: View {
    let title: String
    let resources: Int
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        HStack(spacing: 6) {
            Text(verbatim: TerraformPlanText.escaped(title)).font(.system(size: ChromeMetrics.text(10.5), weight: .semibold, design: .monospaced))
                .foregroundStyle(theme.text2).lineLimit(1).truncationMode(.middle)
            Text(verbatim: "\(resources)").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 12).padding(.top, 8).padding(.bottom, 2)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("terraform.plan.group")
    }
}

/// One row: its symbol, address and what happens; a replace or delete's
/// cause chain under it; ↩ (or a click) its attributes, before → after.
/// Its values only — it observes no model — so a keystroke in the filter
/// or a row opened redraws the rows that changed, not every row.
private struct TerraformPlanRowView: View, Equatable {
    let row: TerraformPlanRow
    let causes: [TerraformCauseChain.Link]
    let expanded: Bool
    let selected: Bool
    /// A risky row's "Used by" (TF-N4), while it is open.
    let usedBy: TerraformUsedBy.Answer?
    let block: TerraformCauseChain.Location?
    let checkout: URL
    /// The rename this row is one side of (TF-N6), and where its blocks go.
    let rename: TerraformMovedBlocks.Pairing?
    let moved: TerraformMovedBlocks.Insertion?
    let removed: TerraformMovedBlocks.Insertion?
    /// What the root's last Lint found in this resource (TF-N2).
    let findings: [TerraformFinding]
    @ObservedObject var theme: ChromeTheme
    let actions: TerraformPlanActions
    /// Plan again with a mode: only this address, or replacing it (2a).
    let plan: (TerraformPlanMode) -> Void
    /// A suggested block written, on the person's press only.
    let write: (TerraformMovedBlocks.Insertion) -> Void
    let press: () -> Void

    nonisolated static func == (a: Self, b: Self) -> Bool {
        a.row == b.row && a.causes == b.causes && a.expanded == b.expanded && a.selected == b.selected && a.usedBy == b.usedBy && a.block == b.block && a.checkout == b.checkout
            && a.rename == b.rename && a.moved == b.moved && a.removed == b.removed && a.findings == b.findings
    }

    private var color: Color {
        switch row.section {
        case .risky, .actions: TerraformPanelView.production
        case .drift: theme.orangeText
        default: theme.text
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(verbatim: row.symbol).font(.system(size: ChromeMetrics.text(12), weight: .bold, design: .monospaced)).foregroundStyle(color)
                    .frame(width: 14)
                Text(verbatim: TerraformPlanText.escaped(row.address)).font(.system(size: ChromeMetrics.text(11.5), design: .monospaced))
                    .foregroundStyle(theme.text).lineLimit(1).truncationMode(.middle).layoutPriority(1)
                if row.count > 1 {
                    Text(verbatim: "×\(row.count)").font(.system(size: ChromeMetrics.text(10.5), weight: .semibold)).foregroundStyle(theme.text2)
                }
                Text(verbatim: row.what).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(row.section == .risky ? color : theme.text3)
                    .lineLimit(1).truncationMode(.tail)
                Spacer(minLength: 0)
            }
            if !causes.isEmpty {
                HStack(spacing: 4) {
                    ForEach(Array(causes.enumerated()), id: \.offset) { _, link in
                        if let location = link.location {
                            Button {
                                actions.open(checkout.appendingPathComponent(location.file), location.line)
                            } label: {
                                Text(verbatim: "← " + link.text).font(.system(size: ChromeMetrics.text(10.5), design: .monospaced))
                            }
                            .buttonStyle(.link)
                            if link.changed {
                                Text("changed in this branch").font(.system(size: ChromeMetrics.text(10), weight: .semibold)).foregroundStyle(theme.accentText)
                            }
                        } else {
                            Text(verbatim: "← " + link.text).font(.system(size: ChromeMetrics.text(10.5), design: .monospaced)).foregroundStyle(theme.text2)
                        }
                    }
                }
                .padding(.leading, 20)
                .accessibilityElement(children: .combine)
                .accessibilityLabel(Text(verbatim: TerraformCauseChain.said(causes)))
                .accessibilityIdentifier("terraform.plan.cause.\(row.address)")
            }
            if let rename {
                HStack(spacing: 6) {
                    Text(verbatim: "↔ " + TerraformPlanText.escaped(rename.said(from: row.address)))
                        .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text2).lineLimit(1).truncationMode(.middle)
                    if let moved {
                        Button("Write a moved Block") { write(moved) }.buttonStyle(.link).font(.system(size: ChromeMetrics.text(10.5)))
                    }
                }
                .padding(.leading, 20)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("terraform.plan.rename.\(row.address)")
            }
            if !findings.isEmpty { lintLines }
            if expanded { detail }
        }
        .padding(.horizontal, 12).padding(.vertical, 4)
        .background(expanded || selected ? theme.rowSel : Color.clear)
        .overlay(alignment: .leading) {
            if selected { Rectangle().fill(theme.accentText).frame(width: 2) }
        }
        .contentShape(Rectangle())
        .onTapGesture(perform: press)
        .contextMenu {
            Button("Copy Address") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(row.address, forType: .string)
            }
            if let block {
                Button("Open Block") { actions.open(checkout.appendingPathComponent(block.file), block.line) }
            }
            if let moved {
                Button(rename?.confidence == .probably ? "Write a moved Block (Probably a Rename)" : "Write a moved Block") { write(moved) }
            }
            if let removed {
                Button("Keep in the Cloud: Write a removed Block (destroy = false)") { write(removed) }
            }
            if row.section != .drift, TerraformCommands.isAddress(row.address) {
                Divider()
                Button("Plan Only This (Partial)") { plan(.targets(row.count > 1 ? row.members.map(\.address) : [row.address])) }
                if row.first?.action != .delete, row.first?.mode == "managed" {
                    Button("Plan Replacing This") { plan(.replace(row.count > 1 ? row.members.map(\.address) : [row.address])) }
                }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("terraform.plan.row.\(row.address)")
    }

    /// The resource's lint findings (TF-N2): the worst two, then how many more.
    private var lintLines: some View {
        VStack(alignment: .leading, spacing: 1) {
            ForEach(findings.prefix(expanded ? 20 : 2), id: \.id) { finding in
                Button {
                    if let file = finding.file { actions.open(checkout.appendingPathComponent(file), finding.line) }
                } label: {
                    Text(verbatim: "⚑ \(finding.tool.rawValue) \(finding.rule): \(finding.message)")
                        .font(.system(size: ChromeMetrics.text(10.5))).lineLimit(expanded ? 3 : 1).truncationMode(.tail)
                        .foregroundStyle(finding.severity == .error ? TerraformPanelView.production : finding.severity == .warning ? theme.orangeText : theme.text2)
                }
                .buttonStyle(.plain)
                .help(finding.place.map { "Open \($0)" } ?? finding.message)
            }
            if findings.count > (expanded ? 20 : 2) {
                Text(verbatim: "+\(findings.count - (expanded ? 20 : 2)) more lint findings").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
            }
        }
        .padding(.leading, 20)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text(verbatim: "\(findings.count) lint finding\(findings.count == 1 ? "" : "s")"))
        .accessibilityIdentifier("terraform.plan.lint.\(row.address)")
    }

    @ViewBuilder private var detail: some View {
        if let change = row.first {
            let diff = TerraformAttributeDiff.lines(change)
            VStack(alignment: .leading, spacing: 1) {
                if row.count > 1 {
                    Text(verbatim: row.members.map(\.address).prefix(50).joined(separator: ", ")).font(.system(size: ChromeMetrics.text(10), design: .monospaced))
                        .foregroundStyle(theme.text3).fixedSize(horizontal: false, vertical: true)
                }
                ForEach(diff.lines) { line in
                    VStack(alignment: .leading, spacing: 1) {
                        HStack(alignment: .firstTextBaseline, spacing: 6) {
                            Text(verbatim: line.path).font(.system(size: ChromeMetrics.text(10.5), design: .monospaced)).foregroundStyle(theme.text)
                                .frame(minWidth: 90, alignment: .leading)
                            if line.text == nil {
                                Text(verbatim: (line.before ?? "(none)") + "  →  " + (line.after ?? "(none)"))
                                    .font(.system(size: ChromeMetrics.text(10.5), design: .monospaced)).foregroundStyle(theme.text2).lineLimit(3)
                            }
                            if line.forces {
                                Text("forces replacement").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(TerraformPanelView.production)
                            }
                        }
                        if let text = line.text {
                            // A long string, or JSON in a string, diffed by line.
                            ForEach(Array(text.enumerated()), id: \.offset) { _, textLine in
                                Text(verbatim: textLine.said)
                                    .font(.system(size: ChromeMetrics.text(10.5), design: .monospaced))
                                    .foregroundStyle(textLine.kind == .removed ? TerraformPanelView.production : textLine.kind == .added ? theme.accentText : theme.text3)
                                    .lineLimit(1).truncationMode(.tail)
                            }
                            .padding(.leading, 12)
                        }
                    }
                }
                if diff.unchanged > 0 {
                    Text(verbatim: "\(diff.unchanged) unchanged attribute\(diff.unchanged == 1 ? "" : "s")").font(.system(size: ChromeMetrics.text(10)))
                        .foregroundStyle(theme.text3)
                }
                if let usedBy {
                    VStack(alignment: .leading, spacing: 1) {
                        Text("USED BY").font(.system(size: ChromeMetrics.text(9.5), weight: .semibold)).foregroundStyle(theme.text3).padding(.top, 4)
                        ForEach(usedBy.lines, id: \.self) { line in
                            Text(verbatim: line).font(.system(size: ChromeMetrics.text(10.5), design: .monospaced))
                                .foregroundStyle(usedBy.isEmpty ? theme.text3 : theme.text2).fixedSize(horizontal: false, vertical: true).textSelection(.enabled)
                        }
                    }
                    .accessibilityElement(children: .contain)
                    .accessibilityIdentifier("terraform.plan.usedBy.\(row.address)")
                }
                if let block {
                    Button {
                        actions.open(checkout.appendingPathComponent(block.file), block.line)
                    } label: {
                        Text(verbatim: "\(block.said)  Open block").font(.system(size: ChromeMetrics.text(10.5), design: .monospaced))
                    }
                    .buttonStyle(.link)
                }
            }
            .padding(.leading, 20).padding(.top, 3)
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("terraform.plan.detail.\(row.address)")
        }
    }
}

/// The plan list's keys (Section 7): an AppKit view behind the rows that
/// takes the keyboard when a row is pressed — SwiftUI's own key handling
/// is macOS 14. Letters reach it only while it is the first responder, so
/// the terminal and the filter field keep theirs. Clicks pass through.
package struct TerraformPlanKeyCatcher: NSViewRepresentable {
    /// Bumped by a row's press: take the keyboard.
    package let request: Int
    package let press: (UInt16, String?) -> Bool
    package let copy: () -> String?

    package func makeNSView(context: Context) -> TerraformPlanKeyView { TerraformPlanKeyView() }

    package func updateNSView(_ view: TerraformPlanKeyView, context: Context) {
        view.press = press
        view.copyText = copy
        guard request != view.request else { return }
        view.request = request
        DispatchQueue.main.async { [weak view] in
            guard let view, let window = view.window else { return }
            window.makeFirstResponder(view)
        }
    }
}

package final class TerraformPlanKeyView: NSView {
    package var press: (UInt16, String?) -> Bool = { _, _ in false }
    package var copyText: () -> String? = { nil }
    package var request = 0

    package override var acceptsFirstResponder: Bool { true }
    package override func hitTest(_ point: NSPoint) -> NSView? { nil }

    package override func keyDown(with event: NSEvent) {
        let modifiers = event.modifierFlags.intersection([.command, .control, .option])
        guard modifiers.isEmpty, press(event.keyCode, event.charactersIgnoringModifiers) else { return super.keyDown(with: event) }
    }

    @objc package func copy(_ sender: Any?) {
        guard let text = copyText() else { return NSSound.beep() }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }
}

/// The shown plan beside another of its root and workspace (TF-N1): what
/// appeared, went, changed action or values — riskier first — and the
/// outputs; Copy as text; Stop Comparing. The masked models only.
private struct TerraformPlanDiffView: View {
    @ObservedObject var pane: TerraformPlanPaneModel
    @ObservedObject var theme: ChromeTheme
    let copy: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 6) {
                if let names = pane.comparedNames() {
                    Text(verbatim: "\(names.older) → \(names.newer)").font(.system(size: ChromeMetrics.text(11), weight: .semibold, design: .monospaced))
                        .foregroundStyle(theme.text).lineLimit(1).truncationMode(.middle)
                }
                if let diff = pane.comparison {
                    Text(verbatim: diff.said).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2).lineLimit(1)
                        .accessibilityIdentifier("terraform.plan.diff.said")
                } else {
                    ProgressView().controlSize(.mini)
                }
                Spacer(minLength: 4)
                if let diff = pane.comparison, let names = pane.comparedNames() {
                    Button("Copy") { copy(diff.text(older: names.older, newer: names.newer)) }.font(.system(size: ChromeMetrics.text(11))).controlSize(.small)
                        .accessibilityIdentifier("terraform.plan.diff.copy")
                }
                Button("Stop Comparing") { pane.compare(with: nil) }.font(.system(size: ChromeMetrics.text(11))).controlSize(.small)
                    .accessibilityIdentifier("terraform.plan.diff.stop")
            }
            .padding(.horizontal, 12).padding(.vertical, 6)
            Divider().opacity(0.4)
            if let diff = pane.comparison {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 6) {
                        if diff.isEmpty {
                            Text(verbatim: diff.said + ".").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
                        }
                        ForEach(diff.rows) { row in rowView(row) }
                        ForEach(diff.outputs, id: \.name) { output in
                            Text(verbatim: "output \(output.name) — \(output.older ?? "—") → \(output.newer ?? "—")")
                                .font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text2).lineLimit(2)
                        }
                    }
                    .padding(12)
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("terraform.plan.diff")
    }

    private func rowView(_ row: TerraformPlanDiff.Row) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 6) {
                Text(verbatim: word(row.change)).font(.system(size: ChromeMetrics.text(10), weight: .semibold)).foregroundStyle(color(row))
                    .frame(width: 64, alignment: .leading)
                Text(verbatim: row.address).font(.system(size: ChromeMetrics.text(11.5), design: .monospaced)).foregroundStyle(theme.text)
                    .lineLimit(1).truncationMode(.middle).textSelection(.enabled)
                Spacer(minLength: 4)
                Text(verbatim: "\(row.older?.rawValue ?? "—") → \(row.newer?.rawValue ?? "—")").font(.system(size: ChromeMetrics.text(10.5), design: .monospaced))
                    .foregroundStyle(row.isRiskier ? TerraformPanelView.production : theme.text3)
            }
            ForEach(row.values.prefix(12), id: \.path) { value in
                Text(verbatim: "\(value.path): \(value.older ?? "—") → \(value.newer ?? "—")").font(.system(size: ChromeMetrics.text(10.5), design: .monospaced))
                    .foregroundStyle(theme.text2).lineLimit(2).padding(.leading, 70).textSelection(.enabled)
            }
            if row.values.count > 12 {
                Text(verbatim: "… \(row.values.count - 12) more").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).padding(.leading, 70)
            }
            if !row.sensitive.isEmpty {
                Text(verbatim: "sensitive in both, not compared: " + row.sensitive.prefix(6).joined(separator: ", ")).font(.system(size: ChromeMetrics.text(10.5)))
                    .foregroundStyle(theme.text3).padding(.leading, 70)
            }
        }
        .accessibilityIdentifier("terraform.plan.diff.row.\(row.address)")
    }

    private func word(_ change: TerraformPlanDiff.Change) -> String {
        switch change {
        case .appeared: "APPEARED"
        case .gone: "GONE"
        case .action: "ACTION"
        case .values: "VALUES"
        }
    }

    private func color(_ row: TerraformPlanDiff.Row) -> Color {
        if row.isRiskier { return TerraformPanelView.production }
        switch row.change {
        case .appeared: return theme.greenText
        case .gone: return theme.text3
        default: return theme.orangeText
        }
    }
}

/// The slot's run menu (TF-U9): this session's runs, newest first, the
/// running and failed marked, each opening in the slot; All Runs shows them
/// as a list (TF-N3). Memory only, as the runs are.
private struct TerraformRunsMenuBar: View {
    @ObservedObject var pane: TerraformPlanPaneModel
    @ObservedObject var registry: TerraformRunRegistry
    @ObservedObject var tests: TerraformTestResults
    @ObservedObject var unlocks: TerraformUnlockModel
    @ObservedObject var theme: ChromeTheme

    static let shown = 15

    var body: some View {
        let rows = TerraformRunsLog.rows(registry: registry, tests: tests, unlocks: unlocks)
        if !rows.isEmpty {
            HStack(spacing: 6) {
                Menu {
                    ForEach(rows.prefix(Self.shown)) { row in
                        Button(TerraformRunsView.mark(row) + " " + row.said) { pane.open(row) }.disabled(!row.opens)
                    }
                    Divider()
                    Button("All Runs (\(rows.count))" as String) { pane.showRuns() }
                } label: {
                    Label("Runs", systemImage: "clock.arrow.circlepath").font(.system(size: ChromeMetrics.text(11)))
                }
                .menuStyle(.borderlessButton).fixedSize()
                .help("This session's plans, drift checks, inits, tests, applies and unlocks — and terraform seen in panes")
                .accessibilityIdentifier("terraform.runs.menu")
                let going = rows.filter { $0.outcome == .going }.count
                if going > 0 {
                    Text(verbatim: "\(going) running").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 12).padding(.top, 4)
        }
    }
}

/// Runs (TF-N3; analysis 6.4 step 4): every run of this session as a row
/// — time, what, root and workspace, worktree, who, counts, result —; ↩ or
/// a press opens one the session still holds.
struct TerraformRunsView: View {
    @ObservedObject var pane: TerraformPlanPaneModel
    @ObservedObject var registry: TerraformRunRegistry
    @ObservedObject var tests: TerraformTestResults
    @ObservedObject var unlocks: TerraformUnlockModel
    @ObservedObject var theme: ChromeTheme
    @State private var picked: String?

    static func mark(_ row: TerraformRunRow) -> String {
        switch row.outcome {
        case .going: "◌"
        case .done: "✓"
        case .failed: "✕"
        case .stopped: "■"
        }
    }

    var body: some View {
        let rows = TerraformRunsLog.rows(registry: registry, tests: tests, unlocks: unlocks)
        VStack(alignment: .leading, spacing: 0) {
            Text(verbatim: "Runs this session · \(rows.count)").font(.system(size: ChromeMetrics.text(12.5), weight: .semibold)).foregroundStyle(theme.text)
                .padding(.horizontal, 12).padding(.vertical, 8)
            Divider().opacity(0.4)
            if rows.isEmpty {
                Text("Nothing has run yet this session.").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2).padding(12)
            }
            List(selection: $picked) {
                ForEach(rows) { row in
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Text(verbatim: Self.mark(row)).foregroundStyle(color(row)).frame(width: 14)
                        Text(verbatim: row.at.formatted(date: .omitted, time: .shortened)).font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                            .foregroundStyle(theme.text3)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(verbatim: row.kind.word + " · " + row.root + (row.workspace.map { " @\($0)" } ?? ""))
                                .font(.system(size: ChromeMetrics.text(12), weight: .medium)).foregroundStyle(theme.text).lineLimit(1).truncationMode(.middle)
                            Text(verbatim: [row.worktree, row.who, row.counts, row.result].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · "))
                                .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(row.outcome == .failed ? TerraformPanelView.production : theme.text2)
                                .lineLimit(2)
                        }
                        Spacer(minLength: 0)
                    }
                    .tag(row.id)
                    .contentShape(Rectangle())
                    .onTapGesture(count: 2) { pane.open(row) }
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("terraform.runs.row.\(row.kind.rawValue)")
                }
            }
            HStack(spacing: 8) {
                Text("↩ opens a plan, a drift check, an init, an apply or a test the session still holds. Kept in memory only.")
                    .font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                Spacer(minLength: 4)
                let row = rows.first { $0.id == picked }
                Button("Open") { if let row { pane.open(row) } }
                    .keyboardShortcut(.defaultAction).controlSize(.small)
                    .disabled(row?.opens != true)
                    .accessibilityIdentifier("terraform.runs.open")
            }
            .padding(.horizontal, 12).padding(.vertical, 5)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("terraform.runs")
    }

    private func color(_ row: TerraformRunRow) -> Color {
        switch row.outcome {
        case .going: theme.accentText
        case .done: theme.greenText
        case .failed: TerraformPanelView.production
        case .stopped: theme.orangeText
        }
    }
}

/// The plan root's last Lint (TF-N2): what each scanner came to, then
/// every finding — its scanner, rule and words, its place to open, and the
/// plan's resource it belongs to, pressed to select that row.
struct TerraformLintSection: View {
    @ObservedObject var scan: TerraformScan
    @ObservedObject var pane: TerraformPlanPaneModel
    let checkout: URL
    @ObservedObject var theme: ChromeTheme
    let open: (URL, Int?) -> Void
    /// Past the first 200, on a press.
    @State private var showsAll = false

    static let help =
        "Lint: tflint, trivy and checkov — each only if it is installed — over this root's files, on a press: no credential, a scratch HOME, nothing fetched. Their findings show here, on the plan's rows and in the editor."

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 6) {
                Text("LINT").font(.system(size: ChromeMetrics.text(10), weight: .semibold)).foregroundStyle(theme.text3)
                Text(verbatim: scan.line + (scan.isGoing ? "" : " · " + TerraformPlanPaneModel.age(since: scan.finished ?? scan.started)))
                    .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text2).lineLimit(2)
                    .accessibilityIdentifier("terraform.plan.lintSummary")
            }
            ForEach(scan.failures, id: \.self) { failure in
                Text(verbatim: failure).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.orangeText).fixedSize(horizontal: false, vertical: true)
            }
            let findings = scan.findings
            ForEach(findings.prefix(showsAll ? findings.count : 200), id: \.id) { finding in
                row(finding)
            }
            if findings.count > 200, !showsAll {
                Button("Show \(findings.count - 200) More" as String) { showsAll = true }.buttonStyle(.link).font(.system(size: ChromeMetrics.text(10.5)))
                    .accessibilityIdentifier("terraform.plan.lintShowAll")
            }
        }
        .padding(.horizontal, 12).padding(.top, 10)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("terraform.plan.lintSection")
    }

    private func row(_ finding: TerraformFinding) -> some View {
        let color = finding.severity == .error ? TerraformPanelView.production : finding.severity == .warning ? theme.orangeText : theme.text2
        let rows = pane.rows(of: finding)
        return VStack(alignment: .leading, spacing: 1) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(verbatim: finding.level).font(.system(size: ChromeMetrics.text(9.5), weight: .bold)).foregroundStyle(color).frame(minWidth: 52, alignment: .leading)
                Text(verbatim: "\(finding.tool.rawValue) \(finding.rule)").font(.system(size: ChromeMetrics.text(10.5), design: .monospaced)).foregroundStyle(theme.text)
                    .lineLimit(1)
                if let place = finding.place, let file = finding.file {
                    Button(place) { open(checkout.appendingPathComponent(file), finding.line) }.buttonStyle(.link).font(.system(size: ChromeMetrics.text(10.5)))
                }
                Spacer(minLength: 0)
            }
            Text(verbatim: finding.message).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text2).fixedSize(horizontal: false, vertical: true)
                .textSelection(.enabled)
            if let first = rows.first {
                Button {
                    pane.showRow(of: finding)
                    pane.takeKeyboard()
                } label: {
                    Text(verbatim: "→ " + TerraformPlanText.escaped(first.address) + (rows.count > 1 ? " +\(rows.count - 1)" : "") + " · " + first.what)
                        .font(.system(size: ChromeMetrics.text(10.5), design: .monospaced))
                }
                .buttonStyle(.link)
            }
        }
        .padding(.vertical, 2)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("terraform.plan.finding.\(finding.tool.rawValue).\(finding.rule)")
    }
}
