import AppKit
import Combine

// MARK: The plan in the right slot (docs/design/terraform/analysis.md 4.3–4.13, 5.5, 6.3)

extension TerminalWindowController {
    /// The diff's added lines feed the cause chains; a root's file written
    /// after its plan marks the plan stale; agents' `tf_plan` reaches the
    /// window of their pane.
    package func wireTerraformPlan() {
        // @Published emits the new value before it lands: the emitted one is used.
        diff.$diffs
            .map { TerraformPlanPaneModel.addedLines($0) }
            .removeDuplicates()
            .sink { [weak self] lines in self?.terraformPlanPane.changedLines = lines }
            .store(in: &cancellables)
        diff.changes
            .sink { [weak self] paths in self?.terraformFilesChanged(paths) }
            .store(in: &cancellables)
        // TF-G2: the hunks that lead to the shown plan's risky rows, marked
        // — only while the changes pane shows the plan's own checkout.
        terraformPlanPane.$causedByLine
            .combineLatest(diff.$root, terraformPlanPane.$run)
            .map { lines, root, run in Self.hunkMarks(lines, root: root, checkout: run?.checkout) }
            .removeDuplicates()
            .sink { [weak self] lines in self?.changesHunkMarks.lines = lines }
            .store(in: &cancellables)
        changesHunkMarks.onPress = { [weak self] path, lines in self?.showPlanRows(causedBy: path, lines: lines) }
        TerraformMCP.startPlan = { card, checkout, pane, mode in
            for controller in NSApp.windows.compactMap({ $0.windowController as? TerminalWindowController }) {
                guard controller.store.liveTabs.contains(where: { $0.terminals.contains { $0.processTag == pane } }) else { continue }
                return await controller.agentPlan(card, checkout: checkout, mode: mode)
            }
            return .failure(TerraformReadFailure(message: "The pane that asked isn't in any window."))
        }
        TerraformMCP.paneModels = { NSApp.windows.compactMap { ($0.windowController as? TerminalWindowController)?.terraformPlanPane } }
        wireTerraformTest()
        sweepTerraformRunsAtLaunch()
    }

    /// The launch's sweep (4.7): what a crashed or quit Overterm left is
    /// removed, its applies still running followed again in the slot.
    /// `again`: a scenario's relaunch, the same path a second time.
    package func sweepTerraformRunsAtLaunch(again: Bool = false) {
        TerraformRunFolder.sweepAtLaunch(again: again) { [weak self] found in self?.reattachTerraformApplies(found) }
    }

    package var terraformPlanActions: TerraformPlanActions {
        var actions = TerraformPlanActions(
            planAgain: { [weak self] run, lock in
                guard let self else { return }
                if let write = run.lockFileWrite {
                    self.writeTerraformLockFile(run.card, write: write, checkout: run.checkout)
                } else if run.kind == .initialize {
                    self.initTerraformRoot(run.card, checkout: run.checkout)
                } else {
                    self.planTerraformRoot(run.card, checkout: run.checkout, lock: lock, mode: run.mode)
                }
            },
            discard: { [weak self] run in
                TerraformRunRegistry.shared.discard(run)
                if self?.terraformPlanPane.run === run { self?.terraformPlanPane.clear() }
            },
            copySummary: { [weak self] run in self?.copyTerraformSummary(run) },
            askWhy: { [weak self] run in self?.askWhy(run: run) },
            askWhyApply: { [weak self] apply in self?.askWhy(apply: apply) },
            planAfterApply: { [weak self] apply in self?.planAgain(after: apply) },
            showApply: { [weak self] apply in self?.showTerraformApply(apply) },
            chooseVarFiles: { [weak self] run, files in
                TerraformRootStore.shared.setVarFiles(files, checkout: run.checkout, root: run.card.path)
                self?.planTerraformRoot(run.card, checkout: run.checkout)
            },
            open: { [weak self] url, line in self?.openInEditor(url, line: line) },
            close: { [weak self] in self?.toggleDiff(nil) },
            apply: { [weak self] run in self?.applyTerraformPlan(run) },
            stopApply: { [weak self] apply in self?.stopTerraformApply(apply) },
            planMode: { [weak self] run, mode in self?.planTerraformAgain(run, mode: mode) },
            testAgain: { [weak self] test in self?.testTerraformRoot(test.card, checkout: test.checkout, file: test.file) },
            forceUnlock: { [weak self] run in self?.forceUnlockTerraform(run) },
            editVarFiles: { [weak self] run in self?.chooseTerraformVarFiles(run.card, checkout: run.checkout) },
            typeInTerminal: { [weak self] run, line in self?.openTerraformTerminal(run.card, typing: line) },
            openURL: { [weak self] url in self?.openInBrowser(url, for: self?.store.selected) },
            writeBlock: { [weak self] run, insertion in self?.writeTerraformBlock(insertion, checkout: run.checkout) },
            writeImports: { [weak self] run in self?.writeTerraformImports(run) },
            queryAgain: { [weak self] run in self?.queryTerraformRoot(run.card, checkout: run.checkout) })
        actions.lint = { [weak self] run in self?.lintTerraformRoot(run.card, checkout: run.checkout) }
        actions.applyPullRequest = { [weak self] apply in self?.terraformApplyPullRequest(apply)?.number }
        actions.postApplyResult = { [weak self] apply in self?.postTerraformApply(apply) }
        actions.stateAfterApply = { [weak self] apply in self?.showTerraformState(after: apply) }
        actions.verifyApply = { [weak self] apply in self?.verifyTerraformApply(apply) }
        actions.verifyOffer = { [weak self] offer, output, read in self?.openTerraformOutput(offer, output: output, read: read) }
        return actions
    }

    /// A suggested `moved` or `removed` block (TF-N6), on the person's
    /// press: the checkout's file opened in the editor and the block put in
    /// as one ordinary edit — undoable, unsaved until the person saves; then
    /// Plan Again shows the rename as a move. Never from an agent, never by
    /// itself. A path that leaves the checkout is refused.
    /// `create`: a new file (TF-N5's `imports.tf`) is made empty first —
    /// never over one that is there, never through a link, its folder
    /// inside the checkout — so the blocks are still an unsaved edit.
    package func writeTerraformBlock(_ insertion: TerraformMovedBlocks.Insertion, checkout: URL, create: Bool = false) {
        let parts = insertion.file.split(separator: "/").map(String.init)
        guard !insertion.file.hasPrefix("/"), !parts.isEmpty, !parts.contains(".."), !parts.contains("."), insertion.file.hasSuffix(".tf") else { return }
        let url = checkout.appendingPathComponent(insertion.file)
        guard let editor, let editorItem else { return }
        if create, !FileManager.default.fileExists(atPath: url.path) {
            func real(_ path: String) -> String? {
                guard let resolved = realpath(path, nil) else { return nil }
                defer { free(resolved) }
                return String(cString: resolved)
            }
            guard let folder = real(url.deletingLastPathComponent().path), let top = real(checkout.path), folder == top || folder.hasPrefix(top + "/")
            else { return }
            let fd = Darwin.open(url.path, O_CREAT | O_EXCL | O_WRONLY | O_NOFOLLOW | O_CLOEXEC, 0o644)
            guard fd >= 0 else { return }
            Darwin.close(fd)
        }
        let target = url.standardizedFileURL.resolvingSymlinksInPath()
        editor.open(url) { [weak self] opened in
            guard opened, let buffer = editor.buffers.first(where: { $0.url?.standardizedFileURL.resolvingSymlinksInPath() == target }) else { return }
            if editorItem.isCollapsed { Motion.shared.setCollapsed(editorItem, false) }
            if Settings.shared.editorOpenZoomed { self?.setEditorZoomed(true) }
            let made = TerraformMovedBlocks.inserted(insertion, into: buffer.storage.string)
            editor.replaceText(of: buffer, with: made.text)
            editor.go(toLine: made.line)
            editor.focus()
        }
    }

    /// The run in the right slot, which takes it (`RightSlot`).
    package func showTerraformPlan(_ run: TerraformPlanRun) {
        terraformPlanPane.show(run)
        if let apply = run.apply { terraformPlanPane.showApply(apply) }
        rightPane.terraformPlanOpened = true
        rightPane.mode = .terraformPlan
        // A zoomed column hides the slot: what was asked for must show.
        if zoomedColumn != nil { setZoomed(nil) }
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    /// The plan's rows `path`'s lines `lines` lead to (TF-G2): the plan
    /// shown in the slot, filtered to them.
    package func showPlanRows(causedBy path: String, lines: ClosedRange<Int>) {
        guard let run = terraformPlanPane.run else { return NSSound.beep() }
        showTerraformPlan(run)
        terraformPlanPane.showRows(causedBy: path, lines: lines)
    }

    /// The marks for the changes pane: the plan's lines when both are of
    /// one checkout, else none.
    package nonisolated static func hunkMarks(
        _ lines: [String: [Int: [TerraformCauseChain.Caused]]], root: URL?, checkout: URL?
    ) -> [String: [Int: [DiffHunkMarks.Item]]] {
        guard let root, let checkout, root.standardizedFileURL.resolvingSymlinksInPath() == checkout.standardizedFileURL.resolvingSymlinksInPath() else {
            return [:]
        }
        return lines.mapValues { byLine in
            byLine.mapValues { caused in caused.map { DiffHunkMarks.Item(id: $0.address, verb: $0.action.rawValue) } }
        }
    }

    /// Runs (TF-N3): the session's runs in the slot.
    package func showTerraformRuns() {
        terraformPlanPane.showRuns()
        rightPane.terraformPlanOpened = true
        rightPane.mode = .terraformPlan
        if zoomedColumn != nil { setZoomed(nil) }
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    /// An apply in the right slot: its progress and Stop (4.7, 6.4) —
    /// from the slot's list of the applies going, the root's card, or a
    /// plan held back by one.
    package func showTerraformApply(_ apply: TerraformApplyRun) {
        terraformPlanPane.showApply(apply)
        rightPane.terraformPlanOpened = true
        rightPane.mode = .terraformPlan
        // A zoomed column hides the slot: what was asked for must show.
        if zoomedColumn != nil { setZoomed(nil) }
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    /// A root's file written after its plan started — while it ran too,
    /// when the plan may have read the old file: the plan is stale (6.3),
    /// said once it lands.
    package func terraformFilesChanged(_ paths: [String]) {
        for run in TerraformRunRegistry.shared.runs where run.kind == .plan && !run.configChanged && (run.isGoing || run.record != nil) {
            let started = run.started
            let folder = run.card.folder.standardizedFileURL.path
            let real = FileTreeModel.realPath(run.card.folder.standardizedFileURL)
            guard paths.contains(where: { $0 == folder || $0 == real || $0.hasPrefix(folder + "/") || $0.hasPrefix(real + "/") }) else { continue }
            let root = run.card.folder
            Task { @MainActor in
                let changed = await TerraformPanelModel.blocking { Self.terraformFilesWritten(in: root, since: started) }
                if changed { run.configChanged = true }
            }
        }
    }

    /// Whether a configuration or var file of `root` was written after `date`. Blocking (stats).
    package nonisolated static func terraformFilesWritten(in root: URL, since date: Date) -> Bool {
        let names = ((try? FileManager.default.contentsOfDirectory(atPath: root.path)) ?? []).prefix(TerraformRootGuess.maxFilesPerFolder)
        return names.contains { name in
            guard name.hasSuffix(".tf") || name.hasSuffix(".tfvars") || name.hasSuffix(".tfvars.json") || name == ".terraform.lock.hcl" else { return false }
            let modified = (try? FileManager.default.attributesOfItem(atPath: root.appendingPathComponent(name).path)[.modificationDate]) as? Date
            return modified.map { $0 > date } ?? false
        }
    }

    // MARK: Plan

    /// The checkout's branch @ commit as the chip says it, when it is the panel's.
    private func terraformBranch(_ checkout: URL) -> String? {
        terraformPanel.checkout?.standardizedFileURL == checkout.standardizedFileURL ? terraformPanel.branchLabel : nil
    }

    /// Plans `card` — the person's click: asked first where 5.3 and 5.5
    /// say (production's first plan this session, a commit not theirs,
    /// risks new against the base branch), then in the slot.
    /// `review`: a review tab's plan of what it reviews (2f) — always asked.
    package func planTerraformRoot(
        _ card: TerraformRootCard, checkout: URL? = nil, lock: TerraformCommands.LockWait = .person, mode: TerraformPlanMode = .normal,
        review: TerraformReviewPlan? = nil
    ) {
        guard let checkout = checkout ?? terraformPanel.checkout else { return NSSound.beep() }
        Task { @MainActor [weak self] in
            guard let self, let run = await self.preparePlan(card, checkout: checkout, lock: lock, agent: nil, mode: mode, review: review) else { return }
            self.showTerraformPlan(run)
            await run.start(settingPath: Settings.shared.terraformPath)
            self.terraformPanel.objectWillChange.send()
        }
    }

    /// An agent's `tf_plan` (D-12): never production — the person plans
    /// and applies there; the first per
    /// root and session asked; `-lock-timeout=0s`; no var file, no flag.
    /// Its `tf_drift` (TF-G11) is the same run with `-refresh-only`, behind
    /// the same guards and the same once-per-root approval: a drift check
    /// runs the same providers with the same credentials. Its Accept into
    /// State stays the person's.
    package func agentPlan(_ card: TerraformRootCard, checkout: URL, mode: TerraformPlanMode = .normal) async -> Result<
        TerraformPlanRun, TerraformReadFailure
    > {
        guard mode.agentMayRun else { return .failure(TerraformReadFailure(message: "Agents plan whole roots or check drift, nothing else.")) }
        if card.isProduction {
            return .failure(TerraformReadFailure(message: "\(card.name) is production: the person plans it, from Overterm's Terraform panel."))
        }
        if let why = TerraformProcessCheck.refused(.plan, backendType: card.facts.backend.type) ?? card.openTofuRefusal {
            return .failure(TerraformReadFailure(message: why + "."))
        }
        guard let run = await preparePlan(card, checkout: checkout, lock: .agent, agent: await MCPAsker.current() ?? "an agent", mode: mode) else {
            return .failure(
                TerraformReadFailure(message: "The person declined the plan of \(card.name), or didn't answer in Overterm in time: nothing was run."))
        }
        showTerraformPlan(run)
        Task { @MainActor in await run.start(settingPath: Settings.shared.terraformPath) }
        return .success(run)
    }

    /// The questions, then the run made and registered (not started).
    private func preparePlan(
        _ card: TerraformRootCard, checkout: URL, lock: TerraformCommands.LockWait, agent: String?, mode: TerraformPlanMode = .normal,
        review: TerraformReviewPlan? = nil
    ) async -> TerraformPlanRun? {
        let registry = TerraformRunRegistry.shared
        if let why = TerraformProcessCheck.refused(.plan, rootClass: card.rootClass)
            ?? TerraformProcessCheck.refused(.plan, backendType: card.facts.backend.type)
        {
            presentTerraformRefusal(why, hcp: why == TerraformProcessCheck.remoteExecutionRefusal ? TerraformHCPLink.url(for: card) : nil)
            return nil
        }
        // An OpenTofu root: Overterm's plan is terraform's (TF-G8).
        if let why = card.openTofuRefusal {
            presentTerraformRefusal(why)
            return nil
        }
        let key = TerraformRootStore.key(checkout: checkout, root: card.path) + "\u{0}" + card.workspace
        let firstOnProduction = card.isProduction && !registry.productionPlanned.contains(key)
        // What its code runs or reaches, now and against the base branch.
        let base =
            review?.base ?? (diff.root?.standardizedFileURL == checkout.standardizedFileURL ? diff.comparison?.mergeBase ?? "HEAD" : "HEAD")
        let baseFacts = await TerraformRunRisks.readBase(checkout: checkout, rootPath: card.path, base: base)
        let config = card.facts.config
        let lockProviders = card.facts.lockProviders
        let fresh = TerraformRunRisks.new(config: config, lockProviders: lockProviders, base: baseFacts)
        let listed = TerraformRunRisks.listed(config: config, lockProviders: lockProviders, plan: nil, base: baseFacts)
        let all = TerraformRunRisks.risks(config: config, lockProviders: lockProviders) + (review?.moduleRisks ?? [])
        let authored = await Self.authoredByPerson(checkout, base: base)
        let changed = await TerraformChangedLines.read(checkout: checkout, root: card.path, base: base)
        let agentKey = key + "\u{0}agent"
        // An agent's: asked once per root and session — and again when its
        // code now runs or reaches something the approved one didn't (D-12, 5.10).
        let agentAllowed = agent != nil && !TerraformPlanGate.agentAsks(approved: registry.agentAllowed[agentKey], risks: all)
        // The profile the run uses: the environment it is built from (never in an isolated run's).
        let profile = AppEnvironment.guardsTerraform ? nil : ShellEnvironment.known()?["AWS_PROFILE"].flatMap { $0.isEmpty ? nil : $0 }
        // What came with the repository and would be started: asked once for each content, whoever plans.
        let providers = TerraformCarriedProviders.shared
        let ownSettings = await TerraformPanelModel.blocking { TerraformEnvironment.settingsFile() }
        let carried = await providers.read(card.folder, .run(settings: ownSettings))
        let carriedIsNew = carried.map { !providers.isAgreed($0) } ?? false
        if !agentAllowed || carriedIsNew,
            let question = TerraformPlanGate.question(
                root: card.name, workspace: card.workspace, rootClass: card.rootClass, profile: profile,
                firstOnProduction: firstOnProduction, authoredByPerson: authored, newRisks: fresh, allRisks: all, agent: agent,
                reviewing: review?.reviewing, unreadModules: review?.unreadModules ?? 0, drift: mode.isRefreshOnly,
                carried: carried?.sentence, carriedIsNew: carriedIsNew)
        {
            let scope = "\(card.rootClass.title.uppercased()) · \(card.name) · workspace \(card.workspace) · \(card.backendSummary)"
            var confirmation = WriteConfirmation(
                title: question.title, scope: scope, production: question.production, detail: question.detail, button: question.button,
                critical: question.production)
            confirmation.returnCancels = carriedIsNew
            if let recorder = terraformPlanQuestionRecorder {
                guard recorder(question) else { return nil }
            } else if agent != nil {
                // An agent's tf_plan: the pane's sheet or an Inbox card (MCPApprovals).
                guard case .allowed = await MCPApprovals.shared.request(confirmation, pane: MCPAsker.pane) else { return nil }
            } else {
                guard await confirmation.ask(on: window) != nil else { return nil }
            }
        }
        if let carried { providers.agree(carried) }
        if card.isProduction { registry.productionPlanned.insert(key) }
        if agent != nil { registry.agentAllowed[agentKey, default: []].formUnion(all) }
        let run = TerraformPlanRun(
            kind: .plan, checkout: checkout, card: card, agent: agent, lockWait: lock,
            varFiles: agent == nil ? TerraformRootStore.shared.varFiles(checkout: checkout, root: card.path) : [],
            branch: review?.branch ?? terraformBranch(checkout), mode: agent == nil || mode.agentMayRun ? mode : .normal)
        run.risks = listed + (review?.moduleRisks ?? [])
        run.changedLines = changed
        // The commit it plans: what Post to Pull Request weighs it by (2f).
        (run.commit, run.uncommitted) = await Self.plannedCommit(checkout, root: card.folder)
        registry.add(run)
        return run
    }

    /// The most commits since the base whose authors are compared.
    package static let maxAuthoredCommits = 500

    /// Whether the person wrote every commit since `base` (5.5: a branch
    /// of a teammate's commits with one of the person's on top isn't
    /// theirs) — HEAD's alone when there are none since it; nil when it
    /// can't be told, which the gate counts as not theirs.
    package static func authoredByPerson(_ checkout: URL, base: String) async -> Bool? {
        let me = try? await Git.run(["config", "user.email"], in: checkout)
        var authors: [String] = []
        if base != "HEAD", let listed = try? await Git.run(["log", "--format=%ae", "-n", "\(maxAuthoredCommits)", "\(base)..HEAD"], in: checkout) {
            authors = listed.split(separator: "\n").map(String.init)
        }
        if authors.isEmpty, let head = try? await Git.run(["log", "-1", "--format=%ae"], in: checkout) {
            authors = [head]
        }
        return TerraformPlanGate.authoredByPerson(authors: authors, me: me)
    }

    /// `hcp`: an HCP root's workspace, offered beside the refusal (TF-G6).
    package func presentTerraformRefusal(_ why: String, hcp: URL? = nil) {
        if let recorder = terraformRefusalRecorder { return recorder(why, hcp) }
        guard let window, window.attachedSheet == nil else { return NSSound.beep() }
        let alert = NSAlert()
        alert.messageText = "Not run"
        alert.informativeText = why
        guard let hcp else { return alert.beginSheetModal(for: window) }
        alert.addButton(withTitle: TerraformHCPLink.title)
        alert.addButton(withTitle: "OK")
        alert.beginSheetModal(for: window) { [weak self] response in
            if response == .alertFirstButtonReturn { self?.openInBrowser(hcp, for: self?.store.selected) }
        }
    }

    // MARK: Init

    /// Init, the person's click (4.13): the fetch list shown first; the
    /// plugin cache offered at the first Init where two worktrees of the
    /// repository have roots; `-lockfile=readonly`, always.
    package func initTerraformRoot(_ card: TerraformRootCard, checkout: URL? = nil) {
        guard let checkout = checkout ?? terraformPanel.checkout else { return NSSound.beep() }
        // An OpenTofu root: Overterm's init is terraform's (TF-G8).
        if let why = card.openTofuRefusal { return presentTerraformRefusal(why) }
        Task { @MainActor [weak self] in
            guard let self else { return }
            let store = TerraformRootStore.shared
            let worktrees =
                1
                + TerraformWorktree.others(self.worktrees.worktrees, of: checkout).filter {
                    FileManager.default.fileExists(atPath: (card.path.isEmpty ? $0.url : $0.url.appendingPathComponent(card.path)).path)
                }.count
            let shell = ShellEnvironment.known() ?? [:]
            if TerraformInitPlan.offersCache(
                answered: store.pluginCache != nil, worktreesWithRoots: worktrees,
                userConfiguresCLI: AppEnvironment.terraformUserConfiguresCLI(shell: shell))
            {
                let taken: Bool
                if let recorder = self.terraformCacheOfferRecorder {
                    taken = recorder()
                } else {
                    taken = await self.askPluginCache(worktrees: worktrees)
                }
                store.setPluginCache(taken)
            }
            let items = TerraformInitPlan.items(config: card.facts.config, lockProviders: card.facts.lockProviders)
            var detail = items.isEmpty ? "Nothing to fetch: no provider or module outside the root." : "What init fetches:\n"
            detail += items.prefix(30).map { item in
                "• \(item.kind == .provider ? "provider" : "module") \(item.name) — \(item.source)" + (item.version.map { " \($0)" } ?? "")
                    + (item.flag.map { "\n   ⚠ \($0)" } ?? "")
            }.joined(separator: "\n")
            detail += "\n\nWith -lockfile=readonly: the lock file is never rewritten. Providers are programs that run with your credentials."
            let carried = await Self.terraformInitCarries(card)
            if let carried { detail += "\n\n" + Self.terraformInitCarried(carried) }
            let question = TerraformPlanGate.Question(title: "Init \(card.name)?", detail: detail, button: "Init", production: card.isProduction)
            if let recorder = self.terraformPlanQuestionRecorder {
                guard recorder(question) else { return }
            } else {
                let confirmation = WriteConfirmation(
                    title: question.title, scope: "\(card.rootClass.title.uppercased()) · \(card.name)", production: card.isProduction, detail: detail,
                    button: "Init")
                guard await confirmation.ask(on: self.window) != nil else { return }
            }
            if let carried { TerraformCarriedProviders.shared.agree(carried) }
            var cache: String?
            if store.pluginCache == true, !AppEnvironment.terraformUserConfiguresCLI(shell: shell) {
                let folder = AppEnvironment.terraformCacheDirectory
                try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
                cache = folder.path
            }
            let run = TerraformPlanRun(kind: .initialize, checkout: checkout, card: card, pluginCache: cache, branch: self.terraformBranch(checkout))
            TerraformRunRegistry.shared.add(run)
            self.showTerraformPlan(run)
            await run.start(settingPath: Settings.shared.terraformPath)
            self.terraformPanel.refresh()
        }
    }

    /// Upgrade Providers… or Add Missing Providers… (TF-G5): the one way
    /// Overterm writes a root's `.terraform.lock.hcl` — the person's
    /// click, asked every time with what is fetched and what the file
    /// locks now; each provider's change said when it ends, the file's
    /// diff in the changes pane. Never an agent's, never an OpenTofu
    /// root's.
    package func writeTerraformLockFile(_ card: TerraformRootCard, write: TerraformCommands.LockFileWrite, checkout: URL? = nil) {
        guard let checkout = checkout ?? terraformPanel.checkout else { return NSSound.beep() }
        if let why = TerraformProviderUpgrade.refusal(agent: nil, openTofu: card.facts.openTofu) { return presentTerraformRefusal(why) }
        if let why = TerraformProcessCheck.refused(.initialize, backendType: card.facts.backend.type) { return presentTerraformRefusal(why) }
        let root = card.folder
        Task { @MainActor [weak self] in
            let locked = await TerraformPanelModel.blocking { TerraformPlanRun.lockVersions(root.appendingPathComponent(".terraform.lock.hcl")) }
            guard let self else { return }
            let items = TerraformInitPlan.items(config: card.facts.config, lockProviders: card.facts.lockProviders)
            var question = TerraformProviderUpgrade.question(write, root: card.name, production: card.isProduction, items: items, locked: locked)
            let carried = await Self.terraformInitCarries(card)
            if let carried { question.detail += "\n\n" + Self.terraformInitCarried(carried) }
            if let recorder = self.terraformPlanQuestionRecorder {
                guard recorder(question) else { return }
            } else {
                let confirmation = WriteConfirmation(
                    title: question.title, scope: "\(card.rootClass.title.uppercased()) · \(card.name)", production: card.isProduction, detail: question.detail,
                    button: question.button)
                guard await confirmation.ask(on: self.window) != nil else { return }
            }
            if let carried { TerraformCarriedProviders.shared.agree(carried) }
            let shell = ShellEnvironment.known() ?? [:]
            var cache: String?
            if TerraformRootStore.shared.pluginCache == true, !AppEnvironment.terraformUserConfiguresCLI(shell: shell) {
                let folder = AppEnvironment.terraformCacheDirectory
                try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
                cache = folder.path
            }
            let run = TerraformPlanRun(
                kind: .initialize, checkout: checkout, card: card, pluginCache: cache, branch: self.terraformBranch(checkout), lockFileWrite: write)
            TerraformRunRegistry.shared.add(run)
            self.showTerraformPlan(run)
            await run.start(settingPath: Settings.shared.terraformPath)
            self.terraformPanel.refresh()
        }
    }

    /// What of the repository's own is there for an init of `card`'s root, or was before it.
    private static func terraformInitCarries(_ card: TerraformRootCard) async -> TerraformCarried? {
        let settings = await TerraformPanelModel.blocking { TerraformEnvironment.settingsFile() }
        return await TerraformCarriedProviders.shared.read(card.folder, .initialize(settings: settings))
    }

    /// Said of an init, which starts none of them itself.
    private static func terraformInitCarried(_ carried: TerraformCarried) -> String {
        carried.sentence + " A plan, a test or validate then starts them: this is a yes to those, too."
    }

    private func askPluginCache(worktrees: Int) async -> Bool {
        let alert = NSAlert()
        alert.messageText = "Share one provider cache between worktrees?"
        alert.informativeText =
            "\(worktrees) worktrees of this repository have Terraform roots, and each init copies its providers again (hundreds of MB for a cloud provider). Overterm can give its own runs one cache, in its own folder (\(AppEnvironment.terraformCacheDirectory.path)), one init at a time. Your ~/.terraformrc and terminals are left alone."
        alert.addButton(withTitle: "Share a Cache")
        alert.addButton(withTitle: "Not Now")
        guard let window else { return alert.runModal() == .alertFirstButtonReturn }
        let response = await withCheckedContinuation { continuation in alert.beginSheetModal(for: window) { continuation.resume(returning: $0) } }
        return response == .alertFirstButtonReturn
    }

    // MARK: Workspace

    /// The chip's menu (4.9): the backend's workspaces; Select writes the
    /// checkout's `.terraform/environment`. A remote backend's list read
    /// before shows at once, with Read Again (TF-U12); else the chip says
    /// it is reading until `workspace list` answers. The menu opens under
    /// the chip, not wherever the mouse went meanwhile.
    package func chooseTerraformWorkspace(_ card: TerraformRootCard, checkout: URL? = nil, readAgain: Bool = false) {
        guard let checkout = checkout ?? terraformPanel.checkout else { return }
        if !readAgain, let names = TerraformWorkspaces.remembered(card) {
            return presentTerraformWorkspaceMenu(card, checkout: checkout, names: names, remembered: true)
        }
        let panel = terraformPanel
        guard !panel.workspaceReading.contains(card.path) else { return }
        panel.workspaceReading.insert(card.path)
        let settingPath = Settings.shared.terraformPath
        Task { @MainActor [weak self] in
            let answer = await TerraformWorkspaces.read(card, checkout: checkout, settingPath: settingPath, binary: self?.terraformWorkspaceBinary)
            panel.workspaceReading.remove(card.path)
            guard let self else { return }
            switch answer {
            case .failed(let why): self.presentTerraformRefusal(why)
            case .names(let names):
                self.presentTerraformWorkspaceMenu(card, checkout: checkout, names: names, remembered: TerraformWorkspaces.remembers(card.facts.backend))
            }
        }
    }

    private func presentTerraformWorkspaceMenu(_ card: TerraformRootCard, checkout: URL, names: [String], remembered: Bool) {
        let entries = TerraformWorkspaces.menu(names: names, current: card.workspace, rootName: card.name, remembered: remembered)
        let anchor = terraformPanel.workspaceAnchors[card.path]?.view
        let anchored = anchor?.window != nil
        if let recorder = terraformWorkspaceMenuRecorder { return recorder(entries, anchored) }
        let menu = NSMenu()
        for entry in entries {
            switch entry {
            case .note(let text):
                let item = NSMenuItem(title: text, action: nil, keyEquivalent: "")
                item.isEnabled = false
                menu.addItem(item)
            case .separator: menu.addItem(.separator())
            case .workspace(let name, let current):
                menu.addItem(
                    ClosureMenuItem(name, state: current ? .on : .off) { [weak self] in
                        self?.selectTerraformWorkspace(name, card: card)
                    })
            case .readAgain:
                menu.addItem(
                    ClosureMenuItem("Read Again") { [weak self] in
                        self?.chooseTerraformWorkspace(card, checkout: checkout, readAgain: true)
                    })
            }
        }
        if let anchor, anchored {
            menu.popUp(positioning: nil, at: NSPoint(x: 0, y: anchor.bounds.maxY + 2), in: anchor)
        } else if let view = window?.contentView {
            // The chip off screen (the panel hidden meanwhile): where the mouse is.
            let point = view.convert(window?.mouseLocationOutsideOfEventStream ?? .zero, from: nil)
            menu.popUp(positioning: nil, at: point, in: view)
        }
    }

    package func selectTerraformWorkspace(_ name: String, card: TerraformRootCard) {
        let settingPath = Settings.shared.terraformPath
        let hasVersionFile = card.facts.hasVersionFile
        let root = card.folder
        Task { @MainActor [weak self] in
            let why = await TerraformPanelModel.blocking { TerraformWorkspaces.select(name, root: root, settingPath: settingPath, hasVersionFile: hasVersionFile) }
            if let why { self?.presentTerraformRefusal(why) }
            self?.terraformPanel.refresh()
        }
    }

    // MARK: Summary, Ask Why

    package func copyTerraformSummary(_ run: TerraformPlanRun) {
        guard let plan = run.plan else { return NSSound.beep() }
        let causes = terraformPlanPane.run === run ? terraformPlanPane.causeTexts() : [:]
        let text = TerraformPlanText.copySummary(plan, root: run.card.name, workspace: run.workspace, branch: run.branch, causes: causes)
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }

    /// The providers a root's lock file pins, said. Blocking.
    package nonisolated static func lockProviders(_ root: URL) -> [String] {
        let lock = (try? String(contentsOf: root.appendingPathComponent(".terraform.lock.hcl"), encoding: .utf8)) ?? ""
        return TerraformLockFile.versions(in: String(lock.prefix(1 << 20))).map { "\($0.address) \($0.version)" }
    }

    /// Ask Why on a failed apply (2.3, 6.4): the apply's diagnostics and
    /// log, not its plan's — a reattached apply's too, which has no plan.
    package func askWhy(apply: TerraformApplyRun) {
        let root = apply.rootFolder
        Task { @MainActor [weak self] in
            let providers = await TerraformPanelModel.blocking { Self.lockProviders(root) }
            guard let self else { return }
            let card = apply.planRun?.card
            let brief = apply.brief(backend: card?.backendSummary, version: apply.planRun?.card.version, providers: providers)
            if let recorder = self.terraformBriefRecorder { return recorder(brief) }
            self.presentTerraformBrief(brief)
        }
    }

    /// Plan Again after an apply: its plan's root again — a reattached
    /// one's from the panel's cards, when the panel shows its checkout.
    package func planAgain(after apply: TerraformApplyRun) {
        if let run = apply.planRun { return planTerraformRoot(run.card, checkout: run.checkout, mode: .normal) }
        guard let root = terraformRoot(of: apply) else {
            return presentTerraformRefusal(
                "Plan \(apply.marker.name) from the " + KeyHints.help("Terraform panel of \(apply.worktree)" as String, command: "terraform.show") + ".")
        }
        planTerraformRoot(root.card, checkout: root.checkout)
    }

    /// Ask Why on a failed plan or init, or a held lock (5.10).
    package func askWhy(run: TerraformPlanRun) {
        let root = run.card.folder
        Task { @MainActor [weak self] in
            let providers = await TerraformPanelModel.blocking { Self.lockProviders(root) }
            guard let self else { return }
            let brief = TerraformAgentBrief.run(
                operation: run.kind == .plan ? "plan" : "init", diagnostics: run.diagnostics, lock: run.lock, log: run.log,
                root: .init(
                    name: run.card.name, workspace: run.workspace, backend: run.card.backendSummary, rootClass: run.card.rootClass,
                    version: run.record?.version ?? run.card.version, providers: providers),
                checkout: run.checkout.path)
            if let recorder = self.terraformBriefRecorder { return recorder(brief) }
            self.presentTerraformBrief(brief)
        }
    }

    // MARK: Menu and palette

    /// Plan Terraform Root: the panel's selected root, else its only one, else the switcher.
    @objc package func planSelectedTerraformRoot(_ sender: Any?) {
        guard Settings.shared.terraformEnabled else { return openSettings(.terraform, focus: "terraform.enabled") }
        let roots = terraformPanel.roots
        if let card = roots.first(where: { $0.path == terraformPanel.selectedPath }) ?? (roots.count == 1 ? roots.first : nil) {
            return planTerraformRoot(card)
        }
        showTerraformSwitcher(sender)
    }

    @objc package func copyTerraformPlanSummary(_ sender: Any?) {
        guard let run = terraformPlanPane.run else { return NSSound.beep() }
        copyTerraformSummary(run)
    }

    /// The palette's rows, each a root's: Plan, Init, State, Check Drift,
    /// Test and Validate (8, TF-U1).
    package func terraformPlanPaletteItems() -> [PaletteItem] {
        guard Settings.shared.terraformEnabled else { return [] }
        var items: [PaletteItem] = []
        // TF-N3: the session's runs, in the slot.
        if !TerraformRunsLog.rows().isEmpty {
            items.append(
                PaletteItem(
                    id: "tf.runs", group: .action, title: "Terraform Runs", subtitle: "This session's plans, drift checks, tests, applies and unlocks",
                    symbol: "clock.arrow.circlepath"
                ) { [weak self] _, _ in self?.showTerraformRuns() })
        }
        for card in terraformPanel.roots {
            let subtitle = "\(card.rootClass.title) · workspace \(card.workspace) · \(card.backendSummary)"
            items.append(
                PaletteItem(id: "tf.plan.\(card.path)", group: .action, title: "Plan \(card.name)", subtitle: subtitle, symbol: "square.stack.3d.up") {
                    [weak self] _, _ in self?.planTerraformRoot(card)
                })
            items.append(
                PaletteItem(id: "tf.init.\(card.path)", group: .action, title: "Init \(card.name)…", subtitle: subtitle, symbol: "arrow.down.circle") {
                    [weak self] _, _ in self?.initTerraformRoot(card)
                })
            // TF-G5: the lock file written, asked every time; never in an OpenTofu root.
            if card.facts.openTofu == nil {
                items.append(
                    PaletteItem(
                        id: "tf.upgradeProviders.\(card.path)", group: .action, title: "Upgrade Providers of \(card.name)…", subtitle: subtitle, symbol: "arrow.up.circle"
                    ) { [weak self] _, _ in self?.writeTerraformLockFile(card, write: .upgrade) })
                if card.facts.needsInit {
                    items.append(
                        PaletteItem(
                            id: "tf.addMissingProviders.\(card.path)", group: .action, title: "Add Missing Providers of \(card.name)…", subtitle: subtitle,
                            symbol: "lock.rotation"
                        ) { [weak self] _, _ in self?.writeTerraformLockFile(card, write: .addMissing) })
                }
            }
            // TF-U1: the card's other verbs, a row each.
            items.append(
                PaletteItem(id: "tf.state.\(card.path)", group: .action, title: "State of \(card.name)", subtitle: subtitle, symbol: "list.bullet.rectangle") {
                    [weak self] _, _ in self?.showTerraformState(card)
                })
            items.append(
                PaletteItem(
                    id: "tf.drift.\(card.path)", group: .action, title: "Check Drift of \(card.name)", subtitle: subtitle, symbol: "arrow.triangle.2.circlepath"
                ) { [weak self] _, _ in self?.checkTerraformDrift(card) })
            items.append(
                PaletteItem(id: "tf.test.\(card.path)", group: .action, title: "Test \(card.name)", subtitle: subtitle, symbol: "checkmark.circle") {
                    [weak self] _, _ in self?.testTerraformRoot(card)
                })
            items.append(
                PaletteItem(id: "tf.validate.\(card.path)", group: .action, title: "Validate \(card.name)", subtitle: subtitle, symbol: "checkmark.seal") {
                    [weak self] _, _ in self?.validateTerraformRoot(card)
                })
        }
        return items
    }
}

extension TerraformRunFolder {
    /// The sweep, once per app, off the main thread.
    /// Applies still running after another launch quit or crashed (4.7)
    /// are handed to `reattach`, on the main thread.
    @MainActor package static func sweepAtLaunch(again: Bool = false, reattach: @escaping @MainActor ([(folder: URL, marker: TerraformApplyMarker)]) -> Void) {
        guard !swept || (again && AppEnvironment.guardsTerraform) else { return }
        swept = true
        Task { @MainActor in
            let found = await TerraformPanelModel.blocking { TerraformRunFolder.sweep() }
            if !found.isEmpty { reattach(found) }
        }
    }

    @MainActor private static var swept = false
}
