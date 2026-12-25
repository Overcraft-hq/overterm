import AppKit
import Combine
import SwiftUI

/// Docker: the page over the body (⌥⌘P), the commands it types into
/// terminal tabs, and the setting that turns it all off.
extension TerminalWindowController {
    package var dockerActions: DockerActions {
        var actions = DockerActions(
            run: { [weak self] command, folder in self?.runDockerCommand(command, in: folder) },
            confirm: { [weak self] title, detail, button, then in self?.confirmDocker(title, detail, button, then) },
            open: { [weak self] url in self?.openDockerLink(url) },
            copy: { text in
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(text, forType: .string)
            },
            settings: { [weak self] in self?.openSettings(.docker) },
            openPage: { [weak self] in self?.toggleDockerPage(nil) },
            showContainer: { [weak self] in self?.showContainer($0) },
            openDatabase: { [weak self] in self?.openContainerDatabase($0) },
            openFile: { [weak self] source, path in self?.openDockerFile(source, path) },
            downloadFile: { [weak self] source, path in self?.downloadDockerFile(source, path) },
            showTab: { [weak self] id in
                guard let self, let tab = self.store.tabs.first(where: { $0.id == id }) else { return }
                // `select` does nothing for the tab already selected: then
                // the page's going gives the keyboard back to its terminal.
                if self.store.showingOverlay != nil { self.hideOverlay(focus: tab.id == self.store.selectedID) }
                self.store.reveal(tab)
            },
            showInActivity: { [weak self] port, proto, pid, tab in self?.showInActivity(.port(port, proto: proto, pid: pid, tab: tab)) },
            edit: { [weak self] url in
                guard let self else { return }
                if self.store.showingOverlay != nil { self.hideOverlay(focus: false) }
                self.openInEditor(url)
            },
            showCopy: { [weak self] url in self?.showDockerReadCopy(url) },
            pickSave: { [weak self] name, then in
                guard let window = self?.window else { return }
                let panel = NSSavePanel()
                panel.nameFieldStringValue = name
                panel.beginSheetModal(for: window) { response in
                    guard response == .OK, let url = panel.url else { return }
                    MainActor.assumeIsolated { then(url) }
                }
            },
            pickOpen: { [weak self] then in
                guard let window = self?.window else { return }
                let panel = NSOpenPanel()
                panel.allowedContentTypes = [.init(filenameExtension: "tar") ?? .data]
                panel.beginSheetModal(for: window) { response in
                    guard response == .OK, let url = panel.url else { return }
                    MainActor.assumeIsolated { then(url) }
                }
            },
            pickFiles: { [weak self] message, then in
                guard let window = self?.window else { return }
                let panel = NSOpenPanel()
                panel.canChooseFiles = true
                panel.canChooseDirectories = true
                panel.allowsMultipleSelection = true
                panel.prompt = "Copy"
                panel.message = message
                panel.beginSheetModal(for: window) { response in
                    guard response == .OK else { return }
                    MainActor.assumeIsolated { then(panel.urls) }
                }
            },
            askName: { [weak self] title, detail, initial, then in
                self?.askForName(title: title, detail: detail, initial: initial, action: "OK") { name in
                    let trimmed = name.trimmingCharacters(in: .whitespaces)
                    guard !trimmed.isEmpty else { return "A name, please." }
                    then(trimmed)
                    return nil
                }
            },
            choose: { [weak self] title, detail, buttons, then in self?.chooseDocker(title, detail, buttons, then) },
            composeUp: { [weak self] target, freePorts in self?.dockerPage.startUp(target, freePorts: freePorts) },
            freePortsUnavailable: { [weak self] project in self?.dockerPage.freePortsUnavailable(project) },
            alert: { [weak self] title, detail in self?.alertDocker(title, detail) },
            askAgent: { [weak self] in self?.askAgent(about: $0) }
        )
        actions.destroy = { [weak self] title, detail, button, then in self?.confirmDocker(title, detail, button, destroys: true, then) }
        actions.confirmTyped = { [weak self] title, detail, button, name, destroys, then in
            self?.confirmDockerTyped(title, detail, button, name: name, destroys: destroys, then)
        }
        actions.showProject = { [weak self] in self?.showDockerProject($0) }
        actions.revealInFinder = { url in NSWorkspace.shared.activateFileViewerSelecting([url]) }
        actions.showInFiles = { [weak self] url in
            guard let self else { return }
            if self.store.showingOverlay != nil { self.hideOverlay(focus: false) }
            self.revealInFiles(url)
        }
        actions.showVolume = { [weak self] name in self?.showDockerVolume(name) }
        actions.closePage = { [weak self] in self?.closeSelectedTab(nil) }
        actions.makeTerminal = { [weak self] command in self?.makeDockerTerminal(command) }
        actions.moveTerminalToTab = { [weak self] terminal in self?.adoptDockerTerminal(terminal) }
        actions.copySecret = { PasteboardMarks.writeSecret($0) }
        return actions
    }

    // MARK: The rail's panel

    /// The panel follows the selected tab's checkout, and holds the
    /// model's poll only while it is on screen.
    package func wireDockerPanel() {
        // The panel's menus and the right-hand pane are the page's verbs —
        // set before the page first opens — acting through the panel.
        dockerPage.actions = dockerActions
        dockerPage.saveList = { [weak self] name, text in
            self?.saveListFile(name, text) { [weak self] problem in self?.dockerPage.exportProblem = problem }
        }
        dockerPanel.verbs = { [weak self] container in
            guard let self else { return [] }
            return self.dockerPage.verbs(for: container, detail: self.dockerPanel.session?.detail) { [weak self] in
                self?.dockerPanel.act($0, on: [container])
            }
        }
        dockerPanel.projectVerbs = { [weak self] project in
            guard let self else { return [] }
            return self.dockerPage.verbs(
                for: project, act: { [weak self] action, containers in self?.dockerPanel.act(action, on: containers) },
                report: { [weak self] in self?.dockerPanel.error = $0 })
        }
        dockerPanel.showRun = { [weak self] session in self?.revealOnDockerPage(DockerPageModel.sessionTag(session)) }
        // The slot's log saved as the page's is (DOCK-U1).
        dockerPanel.saveLog = { [weak self] name, text in self?.dockerPage.saveLogs(name, text) }
        // A project in the slot (DOCK-U5): the page's service verbs, the
        // panel starting and stopping and showing the logs; what its files
        // say, the page's — drawn again when they come.
        dockerPanel.serviceVerbs = { [weak self] service, project in
            guard let self else { return [] }
            return self.dockerPage.verbs(
                for: service, in: project, act: { [weak self] action, containers in self?.dockerPanel.act(action, on: containers) },
                showLogs: { [weak self] service in self?.dockerPanel.showLogs(of: service, in: project) })
        }
        dockerPanel.facts = { [weak self] project in self?.dockerPage.composeFacts(for: project) }
        dockerPage.$composeFacts
            .sink { [weak self] _ in
                guard let panel = self?.dockerPanel, panel.pickedProject != nil else { return }
                panel.objectWillChange.send()
            }
            .store(in: &cancellables)
        // An agent's compose up or down runs in a tab of this window.
        // The window in front when it is asked — not the window that set
        // this last: once that one closed, an approved command ran nowhere
        // while the agent was told it was running.
        DockerMCP.runInTab = { command, folder in
            for window in NSApp.orderedWindows {
                guard let controller = window.windowController as? TerminalWindowController else { continue }
                controller.runDockerCommand(command, in: folder)
                return true
            }
            return false
        }
        // A port a container wanted, held by a process in a tab: any
        // window's, from a one-off census that reads every pane — a tab
        // never visited, a hidden window's, a server started since the last
        // tick (docs/design/activity/analysis.md, 6.12) — where the tabs'
        // pills knew only what the poll had read of the selected tab.
        ContainerSession.tabHolding = { port in
            guard let snapshot = await ActivityMonitor.shared.census() else { return nil }
            var tabs: [(id: UUID, title: String, tags: [String])] = []
            for controller in NSApp.windows.compactMap({ $0.windowController as? TerminalWindowController }) {
                for tab in controller.store.liveTabs { tabs.append((tab.id, tab.title, tab.terminals.map(\.processTag))) }
            }
            return ListeningPorts.tab(holding: port, among: tabs, in: snapshot)
        }
        diff.$root
            .combineLatest(store.$selectedID)
            .sink { [weak self] root, _ in
                // @Published fires before the value lands; the root given is the new one.
                DispatchQueue.main.async { self?.updateDockerCheckout(root: root) }
            }
            .store(in: &cancellables)
        sidebarPanel.$panel
            .sink { [weak self] panel in DispatchQueue.main.async { self?.updateDockerVisibility(panel: panel) } }
            .store(in: &cancellables)
        // The repository's worktrees, for their stacks side by side (DOCK-N1): the emitted list.
        worktrees.$worktrees
            .sink { [weak self] list in
                let shown = list.filter { !$0.isBare && !$0.isPrunable }.map { DockerWorktree(path: $0.path, name: $0.branch ?? $0.path.lastPathComponent) }
                if self?.dockerPanel.worktrees != shown { self?.dockerPanel.worktrees = shown }
            }
            .store(in: &cancellables)
        // The checkout's compose project before it runs: the panel's and the page's.
        dockerPage.checkoutCompose = dockerPanel.checkoutCompose
        DockerModel.shared.$connection
            .map(\.isRunning)
            .removeDuplicates()
            .sink { [weak self] _ in
                // @Published fires before the value lands.
                DispatchQueue.main.async { self?.updateComposeFile() }
            }
            .store(in: &cancellables)
    }

    /// The repository's root, else the tab's own folder. A checkout with a
    /// compose file wants Docker watched — its ports in the pane headers —
    /// whether or not Docker is on screen.
    package func updateDockerCheckout(root: URL?) {
        let folder = root ?? store.selected?.workingDirectory.map { URL(fileURLWithPath: $0) }
        if dockerPanel.checkout != folder { dockerPanel.checkout = folder }
        if Settings.shared.dockerEnabled, dockerPanel.composeFile != nil { DockerModel.shared.start() }
        updateComposeFile()
    }

    /// The checkout's compose file is read while the panel or the page
    /// shows Docker in this window, and the engine answers.
    package func updateComposeFile() {
        let shown = (dockerPanelShown || dockerPage.visible) && Settings.shared.dockerEnabled && DockerModel.shared.connection.isRunning
        dockerPanel.checkoutCompose.update(checkout: dockerPanel.checkout, shown: shown)
    }

    // MARK: Database

    /// A database container's: the connection saved for its server
    /// already, opened and stood on in the panel, else the form.
    package func openContainerDatabase(_ guess: DockerDatabaseGuess.Guess) {
        guard Settings.shared.databaseEnabled, let saved = DatabaseModel.shared.store.saved(like: guess.connection) else {
            return newDatabaseConnection(from: guess)
        }
        showOpenedDatabase(saved)
    }

    /// A saved connection opened in the Database panel, the page aside.
    package func showOpenedDatabase(_ saved: DatabaseConnection) {
        let model = DatabaseModel.shared
        model.expanded.insert(saved.id.uuidString)
        if saved.kind.isStorage {
            Task { await model.storage(saved).open(byPerson: true) }
        } else {
            Task { await model.session(saved).open(byPerson: true) }
        }
        // A sheet's end gave the keyboard to the page's list; the page
        // steps aside, so it goes to the terminal.
        if store.showingOverlay != nil { hideOverlay() }
        showDatabaseConnection(saved.id)
    }

    /// A database container's connection — or a pod's, through its
    /// forward — in the form, filled in. The page steps aside for the
    /// Database panel once it is saved.
    package func newDatabaseConnection(from guess: DockerDatabaseGuess.Guess) {
        guard Settings.shared.databaseEnabled else { return openSettings(.database, focus: "database.enabled") }
        // What the scenarios read: the password only in an isolated run,
        // and only while the form shows — it is the form's, then the
        // keychain's, never kept here (rule 9).
        databaseDraft = DockerDatabaseGuess.Guess(connection: guess.connection, password: AppEnvironment.isIsolated ? guess.password : nil, note: guess.note)
        let model = DatabaseModel.shared
        presentSheet(ended: { [weak self] in self?.databaseDraft?.password = nil }) { [weak self] close in
            DatabaseConnectionForm(
                connection: guess.connection, isNew: true, store: model.store,
                done: { saved in
                    close()
                    if let saved { self?.showOpenedDatabase(saved) }
                }, suggestedPassword: guess.password ?? "", note: guess.note)
        }
    }

    // MARK: A container's or a volume's files

    /// A container's file in the editor.
    package func openContainerFile(_ container: ContainerSummary, _ path: String) { openDockerFile(.of(container), path) }

    /// The largest container or volume file the editor opens.
    package nonisolated static let dockerFileEditLimit = 50 << 20

    /// A container's or a volume's file in the editor: a copy under
    /// Overterm's folder, written back where it came from when the editor
    /// saves it — a volume's through a helper made for the call.
    package func openDockerFile(_ source: DockerFileSource, _ path: String) {
        guard let engine = DockerModel.shared.engine else { return }
        if store.showingOverlay != nil { hideOverlay(focus: false) }
        Task {
            do {
                let (stat, entry) = try await engine.reaching(source, path) { (id: String, at: String) async throws -> (DockerTar.PathStat, DockerTar.Entry) in
                    let stat = try await engine.stat(id, path: at)
                    guard !stat.isDirectory else { throw DockerError(status: 0, message: "\(path) is a folder.") }
                    // Read whole, and held twice on the way: a 3 GB log took
                    // 9 GB for the editor. Saving it to the Mac streams it.
                    guard stat.size <= Self.dockerFileEditLimit else {
                        throw DockerError(
                            status: 0, message: "\(path) is \(DockerBytes.string(stat.size)) — too large for the editor. Save it to the Mac instead.")
                    }
                    return (stat, try await engine.readEntry(id, file: at))
                }
                let local = DockerFiles.localCopy(of: path, from: source, under: AppEnvironment.supportDirectory)
                try FileManager.default.createDirectory(at: local.deletingLastPathComponent(), withIntermediateDirectories: true)
                try entry.data.write(to: local)
                dockerFileCopies[local.path] = DockerFileCopy(
                    source: source, path: path, stat: stat, uid: entry.uid, gid: entry.gid, endpoint: engine.endpoint)
                hookDockerSaves()
                openInEditor(local)
            } catch {
                reportDockerError("Open \(path)", Self.said(error, in: source))
            }
        }
    }

    /// A volume's helper paths in what went wrong, as the volume's.
    package static func said(_ error: Error, in source: DockerFileSource) -> Error {
        guard case .volume = source else { return error }
        return DockerError(status: (error as? DockerError)?.status ?? 0, message: DockerVolumeFiles.said(error.localizedDescription))
    }

    /// A copy made to be read (a resolved compose config), in the editor:
    /// it goes when its tab closes, or the window does.
    package func showDockerReadCopy(_ url: URL) {
        guard let editor else { return }
        dockerReadCopies.insert(url.resolvingSymlinksInPath().path)
        if editor.onBufferClosed == nil {
            editor.onBufferClosed = { [weak self] closed in self?.removeDockerReadCopy(closed.resolvingSymlinksInPath().path) }
        }
        if store.showingOverlay != nil { hideOverlay(focus: false) }
        openInEditor(url)
    }

    package func removeDockerReadCopy(_ path: String) {
        guard dockerReadCopies.remove(path) != nil else { return }
        try? FileManager.default.removeItem(atPath: path)
    }

    package func removeDockerReadCopies() {
        let paths = dockerReadCopies
        paths.forEach(removeDockerReadCopy)
    }

    /// The editor's save goes back where the copy came from too.
    private func hookDockerSaves() {
        guard !dockerSaveHooked, let editor else { return }
        dockerSaveHooked = true
        let saved = editor.onSaved
        editor.onSaved = { [weak self] in
            saved?()
            // The file saved, not the active one: Save at a tab's close is
            // another buffer's, and that container kept its old file.
            guard let self, let url = self.editor?.lastSaved, let copy = self.dockerFileCopies[url.path] else { return }
            self.saveDockerFile(copy, from: url)
        }
    }

    /// What a save found: the file changed there since it was read, or
    /// written — its stat now, if it could be read.
    package enum DockerSave: Sendable {
        case changed
        case written(DockerTar.PathStat?)
    }

    /// Written back with its mode and owner — asked first when the file
    /// changed where it is since it was opened (a process there wrote it,
    /// or another editor). One call: a volume's through one helper. Only
    /// to the engine it came from.
    package func saveDockerFile(_ copy: DockerFileCopy, from local: URL, overwrite: Bool = false) {
        guard let engine = DockerModel.shared.engine else { return reportDockerError("Save \(copy.path)", DockerError.unreachable("Docker isn't running.")) }
        if let refusal = engine.writeRefusal ?? copy.refusal(through: engine.endpoint) {
            return reportDockerError("Save \(copy.path) into \(copy.source.title)", DockerError(status: 0, message: refusal))
        }
        Task {
            do {
                let data = try Data(contentsOf: local)
                let outcome = try await engine.reaching(copy.source, copy.path) { id, at -> DockerSave in
                    let now = try? await engine.stat(id, path: at)
                    if !overwrite, let now, now.size != copy.stat.size || now.mtime != copy.stat.mtime { return .changed }
                    try await engine.write(id, file: at, data: data, mode: Int(copy.stat.mode & 0o777), uid: copy.uid, gid: copy.gid)
                    return .written(try? await engine.stat(id, path: at))
                }
                switch outcome {
                case .changed:
                    let place = if case .volume = copy.source { "the volume" } else { "the container" }
                    confirmDocker(
                        "“\((copy.path as NSString).lastPathComponent)” changed in \(copy.source.title)",
                        "It was written in \(place) after you opened it. Saving replaces that with your copy.", "Replace", destroys: true
                    ) { [weak self] in self?.saveDockerFile(copy, from: local, overwrite: true) }
                case .written(let stat):
                    if let stat { dockerFileCopies[local.path]?.stat = stat }
                }
            } catch {
                reportDockerError("Save \(copy.path) into \(copy.source.title)", Self.said(error, in: copy.source))
            }
        }
    }

    /// A container's or a volume's file or folder to the Mac, where the
    /// user says: streamed from the archive as it comes, never held whole,
    /// its progress in the Files tab's strip (`DockerFileTransfers`). Over
    /// something the user said to replace, it is swapped in once whole.
    package func downloadDockerFile(_ source: DockerFileSource, _ path: String) {
        guard let window, DockerModel.shared.engine != nil else { return }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = (path as NSString).lastPathComponent
        panel.beginSheetModal(for: window) { response in
            guard response == .OK, let url = panel.url else { return }
            MainActor.assumeIsolated {
                DockerFileTransfers.shared.copyOut(path, of: source, to: url, replacing: FileManager.default.fileExists(atPath: url.path))
            }
        }
    }

    /// What the page would say, as a sheet: the page isn't on screen.
    package func alertDocker(_ title: String, _ detail: String) {
        guard let window else { return }
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = detail
        alert.beginSheetModal(for: window)
    }

    package func reportDockerError(_ what: String, _ error: Error) {
        dockerPage.error = "\(what): \(error.localizedDescription)"
        guard let window, store.showingOverlay != .docker else { return }
        let alert = NSAlert()
        alert.messageText = what
        alert.informativeText = error.localizedDescription
        alert.beginSheetModal(for: window)
    }

    // MARK: Attention

    /// A checkout's container dying on its own marks the checkout's tab.
    package func wireDockerAttention() {
        DockerModel.shared.events
            .sink { [weak self] event in
                guard let self, let alert = self.dockerAttention.note(event), Settings.shared.dockerNotifyOnExit,
                    let folder = alert.workingDir, let tab = self.tab(forProjectIn: folder)
                else { return }
                self.markContainerFailure(alert.note, on: tab)
            }
            .store(in: &cancellables)
    }

    /// The tab whose checkout holds a project run in `folder`: the
    /// selected one when it does, else the first.
    package func tab(forProjectIn folder: String) -> Tab? {
        ([store.selected].compactMap { $0 } + store.tabs).first { checkoutHolds($0, folder) }
    }

    /// Whether the tab's checkout (its repository, else its folder) holds a
    /// project run in `folder`.
    package func checkoutHolds(_ tab: Tab, _ folder: String) -> Bool {
        guard let checkout = checkout(of: tab) else { return false }
        return DockerAttention.belongs(folder, to: checkout)
    }

    /// The tab's checkout as the panel and the changes pane see it
    /// (`Tab.checkoutSource`: an agent's folder, an attached checkout), else
    /// its folder; real paths, as Compose's labels say a project's folder.
    /// The shell's folder alone marked, and listed the ports of, another
    /// stack than the one the panel showed for an agent tab.
    private func checkout(of tab: Tab) -> String? {
        let folder = tab.checkoutSource?.root.path ?? tab.workingDirectory
        return folder.map { FileTreeModel.realPath(FileTreeModel.treeRoot(for: $0)) }
    }

    // MARK: Asking an agent

    /// Ask Why, or lines of a log: the container read once, now, then the
    /// Ask Agent sheet. A brief that can't be read (no engine: no secrets
    /// to take out) is said, never sent unscrubbed.
    package func askAgent(about question: DockerAgentQuestion) {
        guard window?.attachedSheet == nil else { return NSSound.beep() }
        Task { [weak self] in
            do {
                let brief = try await DockerAgentBriefing.brief(question, docker: .shared)
                self?.presentDockerBrief(brief)
            } catch {
                self?.reportDockerError("Ask an agent", error)
            }
        }
    }

    /// The sheet, the agents of the container's checkout first, the
    /// closest of them first (`DockerAttention.closeness`); a new one opens
    /// in its compose folder. The git diff is offered when that folder is
    /// in the window's checkout.
    package func presentDockerBrief(_ brief: DockerAgentBrief) {
        guard window?.attachedSheet == nil else { return NSSound.beep() }
        let agents = store.tabs.filter { $0.askableAgent != nil }
        let ranked = agents.enumerated().compactMap { index, tab -> (rank: Int, index: Int, tab: Tab)? in
            guard let folder = brief.folder, let checkout = checkout(of: tab),
                let rank = DockerAttention.closeness(
                    of: checkout, to: folder, isRepository: FileManager.default.fileExists(atPath: checkout + "/.git"))
            else { return nil }
            return (rank, index, tab)
        }
        let mine = ranked.sorted { ($0.rank, $0.index) < ($1.rank, $1.index) }.map(\.tab)
        let ordered = mine + agents.filter { agent in !mine.contains { $0 === agent } }
        let folder = brief.folder.flatMap { FileManager.default.fileExists(atPath: $0) ? $0 : nil } ?? store.selected?.workingDirectory
        let diffHere =
            diff.isRepository
            && brief.folder.map { folder in diff.root.map { DockerAttention.belongs(folder, to: FileTreeModel.realPath($0)) } == true } == true
        presentAskAgent(
            text: brief.text, command: nil, folder: folder, targets: ordered, message: brief.message, subject: brief.subject, parts: brief.parts,
            diff: diffHere)
    }

    // MARK: Ports

    /// The containers' ports follow the containers — and the stacks put on
    /// ports of their own, whose pills say where each came from.
    package func wireDockerPorts() {
        // A worktree removed takes its override with it.
        ComposePortStore.shared.prune()
        DockerModel.shared.$projects
            .dropFirst()
            .sink { [weak self] _ in DispatchQueue.main.async { self?.updateContainerPorts() } }
            .store(in: &cancellables)
        ComposePortStore.shared.$overrides
            .dropFirst()
            .sink { [weak self] _ in
                // @Published fires before the value lands.
                DispatchQueue.main.async {
                    self?.updateContainerPorts()
                    self?.dockerPanel.checkoutCompose.readAgain()
                }
            }
            .store(in: &cancellables)
        // A tab's checkout follows its folder — its shell's, its agent's or
        // the one attached — and so do its containers' ports, whichever tab
        // it is, and a new tab's are made with it. The poll that walked the
        // selected tab redid them every 6 s, and only for that tab.
        store.$tabs
            .dropFirst()
            // @Published says before it changes: read after.
            .receive(on: DispatchQueue.main)
            .sink { [weak self] _ in self?.updateContainerPorts() }
            .store(in: &cancellables)
        store.$tabs
            .map { tabs in
                Publishers.MergeMany(
                    tabs.map { tab in
                        tab.$workingDirectory.map { _ in tab }.merge(
                            with: tab.$agentDirectory.map { _ in tab }, tab.$attachedCheckout.map { _ in tab })
                    }
                )
                // Each says its value as it is subscribed to: the tabs'
                // change itself is the sink above's.
                .dropFirst(tabs.count * 3)
            }
            .switchToLatest()
            .receive(on: DispatchQueue.main)
            .sink { [weak self] tab in self?.updateContainerPorts(of: tab) }
            .store(in: &cancellables)
    }

    package func updateContainerPorts() {
        for tab in store.tabs { updateContainerPorts(of: tab) }
    }

    /// What the compose projects of a tab's checkout publish.
    package func updateContainerPorts(of tab: Tab) {
        let docker = DockerModel.shared
        var ports: [ListeningPort] = []
        // A remote engine's ports are its host's, not this checkout's servers.
        if docker.connection.isRunning, docker.publishedHost == nil, !docker.projects.isEmpty, let checkout = checkout(of: tab) {
            let here = ComposeProjects.projects(docker.projects, in: checkout)
            ports = ComposeProjects.ports(of: here, overrides: ComposePortStore.shared.overrides(of: here))
        }
        // An agent's container's published ports something listens on.
        ports += agentContainerPorts(of: tab).filter { port in !ports.contains { $0.port == port.port } }
        if tab.containerPorts != ports { tab.containerPorts = ports }
    }

    package func updateDockerVisibility(panel: SidebarPanel? = nil) {
        // On screen too: the rail's choice is kept, and a minimized or
        // covered window polled the engine every 15 s with nobody looking.
        let shown =
            sidebarPanelOnScreen && (panel ?? sidebarPanel.panel) == .docker && Settings.shared.dockerEnabled
            && dockerPage.windowVisible
        guard shown != dockerPanelShown else { return }
        dockerPanelShown = shown
        dockerPanel.panelVisible = shown
        if shown { DockerModel.shared.show() } else { DockerModel.shared.hide() }
        updateComposeFile()
    }

    /// The rail's shippingbox: the sidebar, on the Docker panel.
    @objc package func showDockerPanel(_ sender: Any?) {
        guard Settings.shared.dockerEnabled else { return }
        if hidesShownPanel(.docker, sender: sender) { return }
        openSidebarPanel()
        sidebarPanel.panel = .docker
        updateDockerVisibility(panel: .docker)
    }

    /// A container in the right-hand pane, on its logs the first time.
    package func showContainer(_ container: ContainerSummary) {
        dockerPanel.picked = container.Id
        rightPane.containerOpened = true
        rightPane.mode = .container
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    /// A compose project in the right-hand pane (DOCK-U5): where a
    /// container shows — the same slot, no column of its own — on its Logs
    /// the first time.
    package func showDockerProject(_ project: ComposeProject) {
        dockerPanel.pickedProject = project.name
        rightPane.containerOpened = true
        rightPane.mode = .container
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    /// The container's or project's detail closed (the right pane's ×): not
    /// followed any more, its tab gone, the slot given back (`RightSlot`).
    package func closeDockerSlot() {
        dockerPanel.picked = nil
        dockerPanel.pickedProject = nil
        rightPane.dropTab(.container)
        if diffItem?.isCollapsed == false { toggleDiff(nil) } else { updateRightPaneVisibility() }
    }

    /// ⌘F while the right slot has the keyboard and shows the panel's
    /// container's or project's log: its filter (DOCK-U1), not the
    /// terminal's search.
    package func handleDockerSlotCommandKey(_ event: NSEvent) -> Bool {
        guard event.window ?? window === window, event.modifierFlags.intersection([.command, .control, .option, .shift]) == .command,
            event.charactersIgnoringModifiers == "f", dockerPanel.showsLog, focusedColumn == .right
        else { return false }
        dockerPanel.focusLogFilter += 1
        return true
    }

    /// The Docker page, as the window wires it (WorkspacePage).
    package func dockerWorkspacePage() -> WorkspacePage {
        var page = WorkspacePage(.docker)
        // Made the first time it opens.
        page.makeView = { [weak self] in
            guard let self, let theme = self.theme else { return nil }
            self.dockerPage.actions = self.dockerActions
            return NSHostingView(
                rootView: DockerPageView(
                    page: self.dockerPage, docker: .shared, checkoutCompose: self.dockerPanel.checkoutCompose, updates: self.dockerPage.updates,
                    theme: theme, actions: self.dockerActions))
        }
        // The model polls only while a page shows it; events run regardless
        // once it has started.
        page.visibilityChanged = { [weak self] visible in
            self?.dockerPage.visible = visible
            self?.updateComposeFile()
            // The emitted value: `showingOverlay` isn't set yet.
            self?.updateDockerPageHold(pageShowing: visible)
        }
        // Closed, it keeps its selection for the next opening (DOCK-U8): the
        // detail reads nothing while the page is hidden (`visible`).
        page.hasList = true
        page.press = { [weak self] characters in self?.dockerPage.press(characters) ?? false }
        // ⌘F with a log in the detail: its filter (DOCK-U1).
        page.commandPress = { [weak self] characters in self?.dockerPage.commandPress(characters) ?? false }
        // ⌘L over the page means the selected container that failed (lines
        // picked in a log view answer it themselves: `LogLinesTextView`).
        page.askAboutSelection = { [weak self] in self?.dockerPage.askWhySelected() ?? false }
        page.paletteItems = { [weak self] in self?.dockerPaletteItems() ?? [] }
        page.selectedVerbs = { [weak self] in self?.dockerPage.selectedVerbs() }
        page.occlusionChanged = { [weak self] in
            self?.updateDockerWindowVisible()
            self?.updateDockerVisibility()
            self?.updateDockerPageHold()
        }
        page.windowClosing = { [weak self] in self?.dockerWindowClosing() }
        return page
    }

    /// The page declared, and its list given the keyboard when it asks.
    package func wireDockerPage() {
        // Where it was left (DOCK-U8): an isolated run's defaults are its own.
        dockerPage.remember(in: AppEnvironment.defaults)
        // A Dockerfile's Build in a Tab (DOCK-N5): the window in front's.
        DockerfileEditor.runInTab = { command, folder in WindowList.front?.runDockerCommand(command, in: folder) }
        DockerfileEditor.typeInTab = { command, folder in WindowList.front?.newTab(in: folder, typing: command) }
        declarePage(dockerWorkspacePage())
        wireDockerTerminals()
        dockerPage.$focusList
            .dropFirst()
            .sink { [weak self] _ in self?.focusDockerList() }
            .store(in: &cancellables)
    }

    /// View ▸ Docker (⌥⌘P): the page, or back to the terminal from it.
    @objc package func toggleDockerPage(_ sender: Any?) {
        guard Settings.shared.dockerEnabled else { return openSettings(.docker, focus: "docker.enabled") }
        togglePage(.docker)
    }

    /// The keyboard to the list's table (`focusPageList`).
    package func focusDockerList(attempts: Int = 10) { focusPageList(.docker, attempts: attempts) }

    /// The page shows in this window and its list has the keyboard
    /// (`pageListHasKeyboard`).
    package func dockerListHasKeyboard(_ event: NSEvent? = nil) -> Bool { pageListHasKeyboard(.docker, event) }

    /// A key down: the list's when it has the keyboard and the key means
    /// something there (DockerKey) — `handlePageKey`, for Docker's page.
    package func handleDockerKey(_ event: NSEvent) -> Bool { store.showingOverlay == .docker && handlePageKey(event) }

    /// What this window holds of Docker's polling goes with it: kept, the
    /// app reloaded the list every 15 s for good, and Docker Desktop never
    /// rested (Resource Saver) — a closed window still "looking".
    package func dockerWindowClosing() {
        if dockerPanelShown {
            dockerPanelShown = false
            DockerModel.shared.hide()
        }
        if dockerPageHeld {
            dockerPageHeld = false
            DockerModel.shared.hide()
        }
        dockerPage.close()
        dockerPanel.close()
        // Its container shells end with it: its close asked about them.
        dockerPage.terminals.closeAll()
        removeDockerReadCopies()
    }

    /// Holds `DockerModel.show()` while the page shows in a window on
    /// screen, and gives it back otherwise — and when the window closes.
    package func updateDockerPageHold(pageShowing: Bool? = nil) {
        let held = (pageShowing ?? (store.showingOverlay == .docker)) && dockerPage.windowVisible
        guard held != dockerPageHeld else { return }
        dockerPageHeld = held
        if held { DockerModel.shared.show() } else { DockerModel.shared.hide() }
    }

    /// The list's CPU and memory are read only while the window is on
    /// screen at all: under another app's, minimized or the app hidden, it
    /// reads none (`DockerPageModel.windowVisible`). An isolated run stays
    /// in the background (AppDelegate), often under the user's own windows:
    /// there the window says nothing about the run, and counts as shown.
    package func updateDockerWindowVisible() {
        guard !AppEnvironment.isIsolated, let window else { return }
        let shown = window.occlusionState.contains(.visible)
        if dockerPage.windowVisible != shown { dockerPage.windowVisible = shown }
    }

    package func dockerSettingsChanged(_ keys: Set<String> = ["docker.enabled"]) {
        // Agents' Docker tools come and go with the setting.
        BrowserBridge.shared.update()
        if !Settings.shared.dockerEnabled {
            closeOverlay(.docker)
            if sidebarPanel.panel == .docker { sidebarPanel.panel = .files }
            if rightPane.mode == .container { rightPane.mode = .changes }
            rightPane.containerOpened = false
            dockerPanel.picked = nil
            dockerPanel.pickedProject = nil
            updateDockerVisibility()
            DockerModel.shared.stop()
        } else if DockerModel.shared.isWatching, !keys.isDisjoint(with: ["docker.enabled", "docker.endpoint", "docker.context"]) {
            // Another engine, maybe: nothing starts that wasn't started,
            // and an agents' setting reconnects nothing.
            DockerModel.shared.reconnect()
        }
        // The Database panel's Found Here, off or on another engine.
        if !keys.isDisjoint(with: ["docker.enabled", "docker.endpoint", "docker.context"]) { DatabaseModel.shared.restartDiscovery() }
        // The rail lists its icons from the setting: drawn again.
        sidebarPanel.objectWillChange.send()
    }

    /// A command in a new tab: compose in the project's folder, the rest
    /// in the selected tab's (or home).
    package func runDockerCommand(_ command: String, in folder: URL?) {
        let directory =
            folder.flatMap { FileManager.default.fileExists(atPath: $0.path) ? $0 : nil }
            ?? store.selected.flatMap { $0.workingDirectory.map { URL(fileURLWithPath: $0) } }
            ?? FileManager.default.homeDirectoryForCurrentUser
        if store.showingOverlay != nil { hideOverlay(focus: false) }
        newTab(in: directory, running: command)
    }

    /// Asks with the buttons given and Cancel; then the index of the one
    /// chosen. As a sheet: one already attached (New Task's) goes first.
    package func chooseDocker(_ title: String, _ detail: String, _ buttons: [String], _ then: @escaping (Int) -> Void) {
        guard let window else { return }
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = detail
        alert.alertStyle = .warning
        for button in buttons { alert.addButton(withTitle: button) }
        alert.addButton(withTitle: "Cancel")
        let count = buttons.count
        alert.beginSheetModal(for: window) { response in
            let index = response.rawValue - NSApplication.ModalResponse.alertFirstButtonReturn.rawValue
            guard index >= 0, index < count else { return }
            MainActor.assumeIsolated { then(index) }
        }
    }

    /// A write on a production engine (DOCK-G1): the shared sheet in
    /// production's red, the engine named, its name typed — a wrong one
    /// does nothing and says so.
    package func confirmDockerTyped(_ title: String, _ detail: String, _ button: String, name: String, destroys: Bool, _ then: @escaping () -> Void) {
        guard let window else { return }
        let scope = DockerModel.shared.engineGuard?.questionScope ?? (WriteConfirmation.productionMark + name)
        WriteConfirmation(
            title: title, scope: scope, production: true, detail: detail + "\nType \(name) to go on.", button: button, typedName: name, critical: true,
            destroys: destroys
        ).present(on: window) { [weak self] typed in
            guard DestructiveKeys.arms(typed, name: name) else {
                self?.alertDocker("Nothing was done", "The name typed wasn't \(name).")
                return
            }
            then()
        }
    }

    package func confirmDocker(_ title: String, _ detail: String, _ button: String, destroys: Bool = false, _ then: @escaping () -> Void) {
        guard let window else { return }
        if destroys {
            // The shared sheet (D-1): which engine, Return on Cancel.
            let docker = DockerModel.shared
            WriteConfirmation(
                title: title, scope: docker.endpoint?.confirmationScope(runtime: docker.runtime), detail: detail, button: button, destroys: true
            ).present(on: window) { _ in then() }
            return
        }
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = detail
        alert.alertStyle = .warning
        alert.addButton(withTitle: button)
        alert.addButton(withTitle: "Cancel")
        alert.beginSheetModal(for: window) { response in
            guard response == .alertFirstButtonReturn else { return }
            MainActor.assumeIsolated { then() }
        }
    }

    /// A container's port: the browser column when links open inside
    /// (the page steps aside for it), else the default browser.
    package func openDockerLink(_ url: URL) {
        if let dockerLinkRecorder { return dockerLinkRecorder(url) }
        guard BrowserLinks.opensInside(url, policy: Settings.shared.browserLinks), Settings.shared.browserEnabled else {
            NSWorkspace.shared.open(url)
            return
        }
        if store.showingOverlay != nil { hideOverlay(focus: false) }
        openInBrowser(url, for: store.selected)
    }
}

// MARK: The switcher and the palette

extension TerminalWindowController {
    /// ⌃⌘P: the palette, on containers and compose projects. Docker is
    /// started if it wasn't; what it lists comes in as it answers.
    @objc package func showDockerSwitcher(_ sender: Any?) {
        guard Settings.shared.dockerEnabled else { return openSettings(.docker, focus: "docker.enabled") }
        DockerModel.shared.start()
        togglePalette(scope: .container)
    }

    /// Containers came or went while the palette shows them, or what a
    /// project's files say came in (Compose Watch).
    package func watchDockerPalette() -> AnyCancellable {
        DockerModel.shared.$containers.dropFirst().map { _ in () }
            .merge(with: dockerPage.$composeFacts.dropFirst().map { _ in () })
            .sink { [weak self] _ in DispatchQueue.main.async { self?.restockPalette() } }
    }

    /// What the palette offers of Docker: the page, the checkout's stack's
    /// verbs, every container and project. A container's ↩ shows it on
    /// the page; ⌥↩ a shell in it (or starts it); a project's ⌥↩ is `up`.
    package func dockerPaletteItems() -> [PaletteItem] {
        guard Settings.shared.dockerEnabled else { return [] }
        let docker = DockerModel.shared
        var items = [
            PaletteItem(id: "a.docker", group: .action, title: "Docker", subtitle: "Containers, compose projects, logs", symbol: "shippingbox", command: "docker.page") {
                [weak self] _, _ in self?.toggleDockerPage(nil)
            }
        ]
        let stack = dockerPanelStack()
        if !stack.isEmpty {
            let names = stack.map(\.name).joined(separator: ", ")
            items += [
                PaletteItem(id: "a.composeRestart", group: .action, title: "Compose Restart", subtitle: names, symbol: "arrow.clockwise") {
                    [weak self] _, _ in self?.composeRestart(nil)
                },
                PaletteItem(id: "a.composeDown", group: .action, title: "Compose Down…", subtitle: names, symbol: "stop.fill") {
                    [weak self] _, _ in self?.composeDown(nil)
                },
            ]
        }
        // Asked of Compose while the palette shows; restocked when it answers.
        let watched = composeWatchable(stack).filter(dockerPage.watches)
        if !watched.isEmpty {
            items.append(
                PaletteItem(id: "a.composeWatch", group: .action, title: "Compose Watch", subtitle: watched.map(\.name).joined(separator: ", "), symbol: "eye") {
                    [weak self] _, _ in self?.composeWatch(nil)
                })
        }
        if !stack.isEmpty || dockerPanel.composeFile != nil {
            items.append(
                PaletteItem(
                    id: "a.composeUp", group: .action, title: "Compose Up",
                    subtitle: stack.isEmpty
                        ? dockerPanel.currentPlan?.name ?? dockerPanel.composeFile?.lastPathComponent : stack.map(\.name).joined(separator: ", "),
                    symbol: "play.fill"
                ) { [weak self] _, _ in self?.composeUp(nil) })
        }
        guard docker.connection.isRunning else { return items }
        items += docker.projects.map { project in
            PaletteItem(
                id: "d.p.\(project.name)", group: .container, title: project.name,
                subtitle: "\(project.running)/\(project.containers.filter { !$0.isOneOff }.count) running"
                    + (project.workingDir.map { " — " + ($0 as NSString).abbreviatingWithTildeInPath } ?? ""),
                symbol: "square.stack.3d.up"
            ) { [weak self] run, _ in
                guard let self else { return }
                if run {
                    self.revealOnDockerPage(DockerPageModel.projectTag(project.name))
                } else {
                    // Its ports looked at first, as the page's Up does.
                    self.dockerPage.startUp(.project(project))
                }
            }
        }
        items += docker.containers.map { container in
            PaletteItem(
                id: "d.c.\(container.Id)", group: .container, title: container.name,
                subtitle: [DockerStatusStyle.status(container), container.Image].joined(separator: " — "),
                symbol: container.state.isUp ? "shippingbox.fill" : "shippingbox"
            ) { [weak self] run, _ in
                guard let self else { return }
                if run {
                    self.revealOnDockerPage(container.Id)
                } else if container.state == .running {
                    self.runDockerCommand(DockerCommands.shell(in: container, endpoint: docker.endpoint), in: nil)
                } else {
                    self.dockerPage.act(.start, on: [container])
                }
            }
        }
        return items
    }

    /// A named volume on the page: Volumes, it selected, its detail shown
    /// (a container's mount, DOCK-G8).
    package func showDockerVolume(_ name: String) {
        dockerPage.section = .volumes
        dockerPage.filters[.volumes] = nil
        dockerPage.volumeSelection = [name]
        dockerPage.showDetail = true
        if store.showingOverlay != .docker { showOverlay(.docker) }
        focusDockerList()
    }

    /// The page, with this container (or `project:<name>`, or a test run's
    /// `testcontainers:<session>`) selected and in view: the filter
    /// cleared, its project or its run unfolded.
    package func revealOnDockerPage(_ tag: String) {
        dockerPage.section = .containers
        dockerPage.filters[.containers] = nil
        if let container = DockerModel.shared.container(tag) {
            dockerPage.runningOnly = dockerPage.runningOnly && container.state.isUp
            if let project = container.composeProject { dockerPage.collapsed.remove(DockerPageModel.projectTag(project)) }
            if let run = Testcontainers.groupID(of: container) { dockerPage.collapsed.remove(DockerPageModel.sessionTag(run)) }
        }
        if DockerPageModel.session(of: tag) != nil { dockerPage.collapsed.remove(tag) }
        dockerPage.selection = [tag]
        if store.showingOverlay != .docker { showOverlay(.docker) }
        focusDockerList()
    }

    // MARK: The checkout's stack

    /// The selected tab's checkout's compose projects.
    package func dockerPanelStack() -> [ComposeProject] {
        updateDockerCheckout(root: diff.root)
        return dockerPanel.here
    }

    /// Compose Up: the checkout's projects again from their files, or the
    /// compose file at its top when none runs — its project before it
    /// runs, when it was read from the files as they are. Each looks at its
    /// ports first (`DockerPageModel.startUp`).
    @objc package func composeUp(_ sender: Any?) {
        // Off in Settings ▸ Docker, nothing is read or run.
        guard Settings.shared.dockerEnabled else { return openSettings(.docker, focus: "docker.enabled") }
        let stack = dockerPanelStack()
        if stack.isEmpty {
            guard let checkout = dockerPanel.checkout, dockerPanel.composeFile != nil else { return NSSound.beep() }
            // Read from the files as they are: its Up asks first when its
            // name runs from another folder. Either way the command names no
            // project, so Compose takes it from the files.
            if let plan = dockerPanel.currentPlan { return dockerPage.compose("up", plan) }
            dockerPage.startUp(.checkout(checkout))
        } else {
            for project in stack { dockerPage.startUp(.project(project)) }
        }
    }

    @objc package func composeDown(_ sender: Any?) {
        // Off in Settings ▸ Docker, nothing is read or run.
        guard Settings.shared.dockerEnabled else { return openSettings(.docker, focus: "docker.enabled") }
        let stack = dockerPanelStack()
        guard !stack.isEmpty else { return NSSound.beep() }
        let endpoint = DockerModel.shared.endpoint
        confirmDocker(
            stack.count == 1 ? "Take “\(stack[0].name)” down?" : "Take \(stack.count) projects down?",
            "docker compose down stops and removes their containers and networks, in a terminal tab. Their volumes stay.", "Down", destroys: true
        ) { [weak self] in
            for project in stack {
                self?.runDockerCommand(
                    DockerCommands.compose(project, "down", endpoint: endpoint), in: project.workingDir.map { URL(fileURLWithPath: $0) })
            }
        }
    }

    /// Restarted here, through the engine: nothing for a tab to show.
    @objc package func composeRestart(_ sender: Any?) {
        // Off in Settings ▸ Docker, nothing is read or run.
        guard Settings.shared.dockerEnabled else { return openSettings(.docker, focus: "docker.enabled") }
        let stack = dockerPanelStack()
        guard !stack.isEmpty else { return NSSound.beep() }
        dockerPage.act(.restart, on: stack.flatMap(\.containers).filter { !$0.isOneOff })
    }

    /// `compose watch` in a tab for each of the stack's projects with a
    /// service to watch — their files asked about now, Docker on screen or
    /// not; with no stack, the plan's, as Compose Up does. A beep when none
    /// has one.
    @objc package func composeWatch(_ sender: Any?) {
        // Off in Settings ▸ Docker, nothing is read or run.
        guard Settings.shared.dockerEnabled else { return openSettings(.docker, focus: "docker.enabled") }
        let projects = composeWatchable(dockerPanelStack())
        guard !projects.isEmpty else { return NSSound.beep() }
        Task {
            var any = false
            for project in projects where await dockerPage.watch(project) == nil { any = true }
            if !any { NSSound.beep() }
        }
    }

    /// What Compose Watch would watch: the stack, else the plan when it was
    /// read from the files as they are.
    private func composeWatchable(_ stack: [ComposeProject]) -> [ComposeProject] {
        stack.isEmpty ? dockerPanel.currentPlan.map { [$0] } ?? [] : stack
    }
}
