#if E2E
import AppKit
import Foundation

/// What Grew (6, docs/design/disk/analysis.md 6.10, stage 5) over the run's
/// own home (`AppEnvironment.diskHome`): shown first, it has no checkpoint
/// and says so, wanting every known checkout of the census; hidden, it keeps
/// a checkpoint of what it read whole — in the run's own support folder,
/// bytes by checkout and class, no folder's name below a class — and wants
/// nothing; a build folder grows by 150 MB; shown again and read again
/// (`r`), it says "+150 MB of build output since today…", the line first,
/// `<` says why it can't go earlier, ↩ opens the checkout in Checkouts;
/// hidden again within the hour, the checkpoint is replaced, not added.
extension E2ERunner {
    package func diskGrewScenario() async {
        await waitForPrompt()
        let page = app.diskPage
        let census = DiskCensus.shared
        let home = AppEnvironment.diskHome
        DiskSpaceGuard.shared.override = DiskSpace(free: 200_000_000_000, total: 500_000_000_000)
        let file = DiskCheckpoints.file(in: AppEnvironment.diskScansDirectory)
        DiskCheckpoints.forget(file)

        // A repository of the run's own with Build output by rule (`.next`
        // beside `package.json`, ignored by git).
        let repo = home.standardizedFileURL.appendingPathComponent("projects/grew")
        try? FileManager.default.createDirectory(at: repo.appendingPathComponent(".next"), withIntermediateDirectories: true)
        try? Data("{}".utf8).write(to: repo.appendingPathComponent("package.json"))
        try? Data(".next\n".utf8).write(to: repo.appendingPathComponent(".gitignore"))
        try? Data(count: 20_000).write(to: repo.appendingPathComponent("index.ts"))
        try? Data(count: 1_500_000).write(to: repo.appendingPathComponent(".next/first.bin"))
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? await git(["add", "."], in: repo)
        try? await git(["-c", "user.email=e2e@example.com", "-c", "user.name=e2e", "commit", "-q", "-m", "init"], in: repo)
        let repoPath = DiskCensus.standard(FileTreeModel.realPath(repo))
        app.newTab(in: repo)
        await eventually(5) { !self.app.worktrees.worktrees.isEmpty }

        // Shown: no checkpoint yet, every known checkout wanted.
        app.toggleDiskPage(nil)
        check("⌥⌘V opens the Disk page", await eventually(3) { self.app.store.showingOverlay == .disk && page.isShown })
        check("6 is What Grew", page.press("6") && page.section == .grew)
        check("the checkpoints read", await eventually(5) { page.checkpointsRead })
        check("no checkpoint yet, said", page.checkpoints.isEmpty && page.emptySentence == DiskPageModel.noCheckpoint, page.emptySentence)
        check("< says why it can't", page.press("<") && page.keySaid == DiskPageModel.noCheckpoint, page.keySaid ?? "")
        let read = await eventually(20) { page.figures[repoPath].map { !$0.partial && $0.build >= 1_000_000 } ?? false }
        check("the checkout read by the census, its build output by rule", read, "\(page.figures.keys.sorted())")
        check("What Grew is the Mac's: every known checkout wanted", census.wanted(by: page.checkoutsOwner).contains(repoPath))
        let drawn = await eventually(5) { self.app.pages.view(.disk).flatMap { Self.accessibilityElement("disk.list", in: $0) } != nil }
        check("drawn as the page's list", drawn)

        // Hidden: a checkpoint of what it read, nothing wanted.
        app.toggleDiskPage(nil)
        _ = await eventually(3) { self.app.store.showingOverlay != .disk }
        check("hidden, it wants nothing of the census", census.wanted(by: page.checkoutsOwner).isEmpty)
        let kept = await eventually(5) { page.checkpoints.count == 1 && FileManager.default.fileExists(atPath: file.path) }
        check("a checkpoint kept when the page closed", kept, "\(page.checkpoints.count)")
        check("in the run's own support folder", file.path.hasPrefix(AppEnvironment.supportDirectory.path), file.path)
        let text = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
        check("bytes by checkout and class: the checkout's path is there", text.contains(repoPath), text.prefix(300).description)
        check("…and no folder's name below a class", !text.contains(".next") && !text.contains("first.bin") && !text.contains("index.ts"))
        check(
            "its build output as read", page.checkpoints.first?.checkouts.first { $0.path == repoPath }?.classes["build"] == page.figures[repoPath]?.build)

        // The build folder grows.
        try? Data(count: 150_000_000).write(to: repo.appendingPathComponent(".next/grown.bin"))

        // Shown again and read again: what grew, largest first.
        app.toggleDiskPage(nil)
        check("shown again on What Grew", await eventually(3) { self.app.store.showingOverlay == .disk && page.section == .grew })
        check("shown again, every known checkout wanted again", await eventually(5) { census.wanted(by: page.checkoutsOwner).contains(repoPath) })
        let before = census.walks
        let grownSize = (try? FileManager.default.attributesOfItem(atPath: repo.appendingPathComponent(".next/grown.bin").path)[.size] as? Int) ?? -1
        page.selection = ["grew:checkout:build:" + repoPath]
        check("r reads every part again, a line selected or not", page.press("r") && census.walks > before, "size \(grownSize), \(page.keySaid ?? "")")
        let grew = await eventually(30) {
            page.growthRows().first.map { $0.target == repoPath && $0.diskClass == "build" && ($0.delta ?? 0) >= 150_000_000 } ?? false
        }
        check(
            "the checkout's build output grew, the first line", grew,
            "\(page.growthRows().map { "\($0.name) \(String(describing: $0.delta))" }) now \(String(describing: page.figures[repoPath])) then \(String(describing: page.checkpoints.first?.checkouts)) wanted \(page.wantedCheckouts.sorted())"
        )
        let summary = page.grewSummary ?? ""
        check("the sentence: +… of build output since today", summary.hasPrefix("+") && summary.contains("of build output since today"), summary)
        check("the list shows it", page.rows(filter: "").first?.id == "grew:checkout:build:" + repoPath, "\(page.rows(filter: "").map(\.id))")
        // The header's checkpoint menu, drawn (a plain Text, the sentence
        // beside it, is not in the tree this walk reads).
        let picker = await eventually(5) {
            guard let view = self.app.pages.view(.disk) else { return false }
            return Self.accessibilityElements(under: view).contains { ($0.label ?? $0.title ?? "").hasPrefix("Since ") }
        }
        check("the checkpoint's menu drawn in the header", picker)
        check("> at the newest says so", page.press(">") && page.keySaid == "Already the latest checkpoint", page.keySaid ?? "")
        check("c is not for a line of What Grew, said", page.press("c") && page.keySaid != nil, page.keySaid ?? "")
        page.selection = ["grew:checkout:build:" + repoPath]
        check("↩ shows the checkout in Checkouts", page.press("\r") && page.section == .checkouts && page.selection == ["checkout:" + repoPath], "\(page.selection)")
        check("back to What Grew", page.press("6") && page.section == .grew)

        // Hidden again within the hour: replaced, not added.
        app.toggleDiskPage(nil)
        _ = await eventually(3) { self.app.store.showingOverlay != .disk }
        await pause(1)
        let replaced = await eventually(5) {
            page.checkpoints.count == 1 && (page.checkpoints.first?.checkouts.first { $0.path == repoPath }?.classes["build"] ?? 0) >= 150_000_000
        }
        check("within the hour the checkpoint is replaced, not added", replaced, "\(page.checkpoints.count)")
        check("and nothing is wanted", census.wanted(by: page.checkoutsOwner).isEmpty)
        try? FileManager.default.removeItem(at: repo.appendingPathComponent(".next/grown.bin"))
        DiskSpaceGuard.shared.override = nil
    }
}
#endif
