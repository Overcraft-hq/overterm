import AppKit
import Overterm
import OvertermDisk
import OvertermDocker
import OvertermKubernetes
import OvertermTerraform

/// Move to Trash by rule (docs/design/disk/analysis.md, stage 3; 6.8), the
/// window's half: what runs in a checkout's folder, mounts it or writes its
/// checkout's state — read off the main thread from one census, never a
/// scan of its own —, the review's question with what is refused now left
/// out and said, the name typed where 6.8 asks (a tab open on a
/// checkout's Dependencies, a production Terraform root or Kubernetes
/// binding, more than ten folders), and at the button everything read
/// again before `DiskReclaim` reads the class, git and the identity.
extension TerminalWindowController {
    /// How long the question waits for what runs in the folders.
    package static let diskLiveWait: Duration = .seconds(4)

    /// Checks 3–5 of 6.8 for `paths` (each folder → its checkout): the
    /// processes in it or holding a file open there (`WorktreeProcesses`
    /// over one census, a tab's too; an isolated run's own alone), the containers that
    /// bind-mount it or a folder above or inside it, a terraform run of
    /// Overterm's in its checkout. A folder whose processes weren't read in
    /// time has `processes` nil — refused, never "nothing".
    package func diskLiveFacts(_ paths: [String: String]) async -> [String: DiskLiveFacts] {
        guard !paths.isEmpty else { return [:] }
        var facts: [String: DiskLiveFacts] = [:]
        let folders = paths.keys.sorted()
        // Containers and terraform from the models the app already has.
        let containers = Settings.shared.dockerEnabled ? DockerModel.shared.containers : []
        let registry = TerraformRunRegistry.shared
        var writes: [String: String] = [:]
        for run in registry.runs where run.isGoing {
            writes[DiskReclaimCheck.standard(FileTreeModel.realPath(run.checkout))] = "a plan or an init of “\(run.card.name)”"
        }
        for apply in registry.goingApplies {
            writes[DiskReclaimCheck.standard(FileTreeModel.realPath(URL(fileURLWithPath: apply.marker.checkout)))] = "an apply of “\(apply.marker.name)”"
        }
        for folder in folders {
            var live = DiskLiveFacts(processes: nil)
            let spellings = Self.diskSpellings(folder)
            live.mountedBy = containers.filter { container in
                (container.Mounts ?? []).contains { mount in
                    guard mount.`Type` == "bind", let given = mount.Source else { return false }
                    let source = given.hasPrefix("/host_mnt/") ? String(given.dropFirst("/host_mnt".count)) : given
                    return spellings.contains { DiskReclaimCheck.isInside(source, $0) || DiskReclaimCheck.isInside($0, source) }
                }
            }.map(\.name)
            if let checkout = paths[folder] { live.terraformWrite = writes[DiskReclaimCheck.standard(FileTreeModel.realPath(URL(fileURLWithPath: checkout)))] }
            facts[folder] = live
        }
        // What runs: once over every folder; by folder only when something does.
        guard let snapshot = await Self.census(within: .seconds(2)) else { return facts }
        var only: Set<ActivityProcessID>?
        if AppEnvironment.isIsolated {
            var context = ActivityMonitor.shared.context
            LeftBehindLedger.shared.fill(&context)
            only = WorktreeProcesses.runsOwn(in: snapshot, tags: Set(context.panes.map(\.tag) + context.retired.map(\.pane.tag)), run: OvertermRun.current.marker)
        }
        let scope = only
        let deadlineSpan = Self.worktreeReadDeadline
        let read: [String: [String]]? = await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async { @Sendable in
                let kernel = LiveActivityKernel()
                let deadline = kernel.uptime() + deadlineSpan
                let all = folders.flatMap(Self.diskSpellings)
                let first = WorktreeProcesses.read(all, in: snapshot, kernel: kernel, app: getpid(), deadline: deadline, only: scope, appChildren: true)
                guard first.complete else { return continuation.resume(returning: nil) }
                var named: [String: [String]] = [:]
                for folder in folders { named[folder] = [] }
                if !first.found.isEmpty {
                    let found = Set(first.found.map(\.identity))
                    for folder in folders {
                        let each = WorktreeProcesses.read(
                            Self.diskSpellings(folder), in: snapshot, kernel: kernel, app: getpid(), deadline: deadline, only: scope.map { $0.intersection(found) } ?? found, appChildren: true)
                        guard each.complete else { return continuation.resume(returning: nil) }
                        named[folder] = each.found.map { "\($0.name) (pid \($0.identity.pid))" }
                    }
                }
                continuation.resume(returning: named)
            }
        }
        guard let read else { return facts }
        for folder in folders { facts[folder]?.processes = read[folder] }
        return facts
    }

    /// A folder as given and as the kernel says it (`/private/var`…).
    nonisolated static func diskSpellings(_ folder: String) -> [String] {
        let url = URL(fileURLWithPath: folder)
        return Array(Set([url.standardizedFileURL.path, url.resolvingSymlinksInPath().path, FileTreeModel.realPath(url)])).sorted()
    }

    /// The checkouts with a tab open, in any window (6.8: Dependencies in
    /// one is typed).
    package func diskCheckoutsWithTabs() -> Set<String> {
        var open = Set<String>()
        for window in (NSApp as NSApplication?)?.windows ?? [] {
            guard let controller = window.windowController as? TerminalWindowController else { continue }
            for tab in controller.store.tabs { if let path = controller.diskCheckout(of: tab) { open.insert(DiskReclaimCheck.standard(path)) } }
        }
        return open
    }

    /// Of `checkouts`, those with a production Terraform root (as the agent
    /// guard last decided; unknown is not production here — the guard
    /// decides on its own) or bound to a production Kubernetes context.
    package func diskProductionCheckouts(_ checkouts: Set<String>) -> Set<String> {
        let contexts = Settings.shared.kubernetesContexts
        return checkouts.filter { checkout in
            let url = URL(fileURLWithPath: checkout)
            if TerraformAgentGuards.shared.known(url) == true { return true }
            guard let context = KubeBindingStore.shared.binding(for: url)?.context else { return false }
            return KubeClassifier.classify(context: context, cluster: nil, set: contexts[context]?.contextClass) == .production
        }
    }

    /// The review's question (6.8): every row read again now — never-list,
    /// class, scan's age, what runs — those refused left out and listed;
    /// the rest asked with the union's Frees and the name typed where 6.8
    /// asks; at the button, what runs read again, then `DiskReclaim`.
    package func diskReview(_ request: DiskTrashRequest, done: @escaping @MainActor ([String]) -> Void) {
        let context = request.context
        let checkouts = Dictionary(request.review.compactMap { row in row.checkout.map { (row.item.path, $0) } }, uniquingKeysWith: { first, _ in first })
        Task { @MainActor [weak self] in
            guard let self, let window = self.window else { return }
            let live = await self.diskLiveFacts(checkouts)
            var kept: [DiskReviewRow] = []
            var refused: [String] = []
            for row in request.review {
                if let why = Self.diskReviewRefusal(row, context: context, live: live) {
                    refused.append("\(DiskBytes.tilde(row.item.path, home: context.home)): \(why)")
                } else {
                    kept.append(row)
                }
            }
            guard !kept.isEmpty else { return self.diskSayNow("Not moved to the Trash", refused) }
            let frees = DiskReview.frees(kept, tables: request.tables)
            let items = kept.map(\.item)
            let typed = DiskReclaimCheck.typedName(
                items, context: context, tabsOpen: self.diskCheckoutsWithTabs(), production: self.diskProductionCheckouts(Set(checkouts.values.map(DiskReclaimCheck.standard))))
            let title = kept.count == 1 ? "Move “\(kept[0].item.name)” to the Trash?" : "Move \(kept.count) folders to the Trash?"
            let asked = WriteConfirmation(
                title: title, scope: "This Mac · " + Self.diskScope(items.map(\.path)), detail: DiskReview.detail(kept, frees: frees, home: context.home, refused: refused),
                button: "Move to Trash", typedName: typed, destroys: true)
            asked.present(on: window) { [weak self] _ in
                guard let self else { return }
                Task { @MainActor in
                    // At the button: what runs read again (6.8, at the press).
                    let now = await self.diskLiveFacts(checkouts)
                    DiskQueues.walk.async { @Sendable in
                        let outcome = DiskReclaim.run(items, context: context, live: now)
                        Task { @MainActor in
                            done(outcome.moved)
                            guard !outcome.skipped.isEmpty else { return }
                            self.diskSayNow("Not everything went to the Trash", outcome.skipped.map { "\(DiskBytes.tilde($0.path, home: context.home)): \($0.why)" })
                        }
                    }
                }
            }
        }
    }

    /// Why a reviewed row is left out now; nil: asked. The never-list, the
    /// scan's age (10 minutes), the class as listed, what runs.
    package static func diskReviewRefusal(_ row: DiskReviewRow, context: DiskReclaimContext, live: [String: DiskLiveFacts], now: Date = Date()) -> String? {
        let facts = DiskPathFacts.read(row.item.path)
        if let why = DiskReclaimCheck.refusal(row.item, facts: facts, context: context) { return why }
        if let listed = row.item.identity, listed != facts.identity { return "It changed since it was listed — something else is at that path now: Scan Again." }
        if let scanned = row.scanned, now.timeIntervalSince(scanned) > DiskPageModel.stale { return "The scan that listed it is older than 10 minutes: Measure Again." }
        guard row.checkout != nil else { return nil }
        return DiskReclaimCheck.liveRefusal(row.item, live: live[row.item.path])
    }

    func diskSayNow(_ title: String, _ lines: [String]) {
        guard let window, !lines.isEmpty else { return }
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = lines.prefix(10).joined(separator: "\n")
        alert.beginSheetModal(for: window, completionHandler: nil)
    }
}
