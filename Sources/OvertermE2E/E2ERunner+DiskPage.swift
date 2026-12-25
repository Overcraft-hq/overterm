#if E2E
import AppKit
import Foundation

/// The Disk page (⌥⌘V, docs/design/disk/analysis.md stage 2) over the
/// run's own home (`AppEnvironment.diskHome`, a folder of its support
/// directory — never the user's): hidden, it wants nothing of the census
/// and measures nothing; shown, Checkouts lists the run's own checkouts —
/// a repository and a worktree inside it, the worktree counted on its own
/// row and Frees never summed —, the ladder narrows to the tab's checkout
/// and back, a key that can't act says why; Tools measures the run's
/// caches, a cache's Clean asked, cancelled, then typed into a tab and
/// left for Return; Folders scans nothing unasked, a repository's Move to
/// Trash refused with why, a plain folder's asked, cancelled, then moved —
/// into the run's own Trash (`DiskGate`), nothing else moved; Volume reads
/// the guard's stand-in and no snapshot; Activity's `4` opens the page.
extension E2ERunner {
    package func diskPageScenario() async {
        await waitForPrompt()
        let page = app.diskPage
        let census = DiskCensus.shared
        let home = AppEnvironment.diskHome
        func write(_ relative: String, bytes: Int) {
            let url = home.appendingPathComponent(relative)
            try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? Data(count: bytes).write(to: url)
        }
        write(".npm/_cacache/index-v5/e2e", bytes: 64 * 1_024)
        write("Library/Developer/Xcode/DerivedData/E2E-abc/Build/x.o", bytes: 2 * 1_048_576)
        // Two folders' caches, for Clean Selected's Trash.
        write(".gradle/caches/modules-2/e2e.jar", bytes: 256 * 1_024)
        write(".cache/puppeteer/chrome/e2e.bin", bytes: 128 * 1_024)
        // Under the 10 GB default: the guard says so — a stand-in, as an
        // isolated run reads no volume.
        DiskSpaceGuard.shared.override = DiskSpace(free: 5_000_000_000, total: 500_000_000_000)

        // A repository of the run's own, a worktree inside it (as
        // `.worktrees/` holds them), a tab in each.
        let repo = home.standardizedFileURL.appendingPathComponent("projects/app")
        try? FileManager.default.createDirectory(at: repo.appendingPathComponent("node_modules/pkg"), withIntermediateDirectories: true)
        try? Data(count: 1_200_000).write(to: repo.appendingPathComponent("node_modules/pkg/index.js"))
        try? Data(count: 20_000).write(to: repo.appendingPathComponent("main.ts"))
        try? Data("{}".utf8).write(to: repo.appendingPathComponent("package.json"))
        try? Data("node_modules\n.worktrees\n".utf8).write(to: repo.appendingPathComponent(".gitignore"))
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? await git(["add", "."], in: repo)
        try? await git(["-c", "user.email=e2e@example.com", "-c", "user.name=e2e", "commit", "-q", "-m", "init"], in: repo)
        try? await git(["worktree", "add", "-q", "-b", "feature", ".worktrees/feature"], in: repo)
        let worktree = repo.appendingPathComponent(".worktrees/feature")
        try? FileManager.default.createDirectory(at: worktree.appendingPathComponent("build"), withIntermediateDirectories: true)
        // Over `DiskScanner.keepMinimum`: a smaller one is folded into its
        // parent by the walk and counted with the outer row.
        try? Data(count: 1_500_000).write(to: worktree.appendingPathComponent("build/out.bin"))
        // As the page and the census key them (`DiskCensus.standard`).
        let repoPath = DiskCensus.standard(FileTreeModel.realPath(repo))
        let worktreePath = DiskCensus.standard(FileTreeModel.realPath(worktree))
        app.newTab(in: repo)
        await eventually(5) { self.app.worktrees.worktrees.count >= 2 }

        // Hidden, the page reads nothing.
        check("the page isn't open", app.store.showingOverlay != .disk && !page.isShown)
        await pause(1)
        check("hidden, it wants nothing of the census", census.wanted(by: page.checkoutsOwner).isEmpty && census.wanted(by: page).isEmpty)
        check("…and measures nothing", page.measuredAt == nil && page.caches.isEmpty)

        // ⌥⌘V: Checkouts first, the Mac's (D-6).
        app.toggleDiskPage(nil)
        check("⌥⌘V opens the Disk page", await eventually(3) { self.app.store.showingOverlay == .disk && page.isShown })
        page.setScope(.mac)
        page.section = .checkouts
        let drawn = await eventually(5) { self.app.pages.view(.disk).flatMap { Self.accessibilityElement("disk.list", in: $0) } != nil }
        check("drawn as a page of its own", drawn)
        let listed = await eventually(10) { Set(page.known.map(\.path)).isSuperset(of: [repoPath, worktreePath]) }
        check("Checkouts lists the run's repository and its worktree", listed, "\(page.known.map(\.path))")
        let read = await eventually(20) { page.figures[repoPath] != nil && page.figures[worktreePath] != nil }
        check("each read by the census, wanted while shown", read, "\(page.figures.keys.sorted())")
        check("wanted by the page's owner", census.wanted(by: page.checkoutsOwner).isSuperset(of: [repoPath, worktreePath]))
        let outer = page.figures[repoPath]
        let inner = page.figures[worktreePath]
        check(
            "the worktree is left out of its repository's row",
            (outer?.nested ?? 0) == 1 && (outer?.size ?? 0) < (outer?.wholeSize ?? 0), "outer \(String(describing: outer))")
        check("so the repository's own Frees isn't said", outer?.frees == nil)
        check("the worktree's own is", inner?.frees != nil)
        let rows = page.rows(filter: "")
        let group = rows.first { $0.id.hasPrefix("group:") }
        if case .checkout(let header) = group {
            check(
                "the repository's group says the union's Frees, never a sum",
                header.figures?.frees == outer?.wholeFrees && header.figures?.size == outer?.wholeSize, "\(String(describing: header.figures))")
        } else {
            check("grouped by repository", false, "\(rows.map(\.id))")
        }
        check("node_modules is Dependencies", (outer?.dependencies ?? 0) >= 1_000_000)
        await capture("checkouts")
        check("is:idle keeps out a checkout with a tab", !page.rows(filter: "is:idle").contains { $0.id == "checkout:" + repoPath })

        // A key that can't act says why (rule 6).
        page.selection = ["checkout:" + repoPath]
        check("⌫ on the main checkout is refused", page.press("\u{7F}") && window.attachedSheet == nil)
        check("…and says why", page.keySaid?.contains("main checkout") == true, page.keySaid ?? "")
        check("c on a checkout is refused, said", page.press("c") && page.keySaid?.contains("Tools") == true, page.keySaid ?? "")

        // The ladder: the selected tab's checkout, then the tab, then back.
        check("[ narrows to the tab's checkout", page.press("[") && page.scope == .checkout && page.scopeCheckout == repoPath, page.scopeTitle)
        check("only its row", page.rows(filter: "").map(\.id) == ["checkout:" + repoPath], "\(page.rows(filter: "").map(\.id))")
        check("wanting only it", census.wanted(by: page.checkoutsOwner) == [repoPath])
        check("[ again: the tab, followed", page.press("[") && page.scope == .tab)
        check("] goes back", page.press("]") && page.press("]") && page.scope == .mac)

        // Tools: the run's caches, measured on Disk's queues.
        check("2 is Tools", page.press("2") && page.section == .tools)
        let measured = await eventually(20) {
            ["npm", "xcode-derived"].allSatisfy { id in page.caches.contains { $0.id == id && $0.state == .measured && ($0.bytes ?? 0) > 0 } }
        }
        check("the run's own caches measured: npm's and DerivedData", measured, "\(page.caches.map { "\($0.id) \($0.sizeText)" })")
        check("and Checkouts let go", census.wanted(by: page.checkoutsOwner).isEmpty)
        await capture("tools")
        check(
            "nothing of the user's home is listed",
            page.caches.allSatisfy { $0.entry.paths.allSatisfy { $0.hasPrefix(home.standardizedFileURL.path) || $0.hasPrefix(AppEnvironment.supportDirectory.path) } },
            "\(page.caches.flatMap(\.entry.paths))")
        check(
            "a feature's rows are checked: Overterm's own, Reveal only",
            page.caches.filter { $0.id.hasPrefix("source:overterm:") }.allSatisfy { if case .none = $0.entry.clean { return true } else { return false } })
        // The banner is drawn on the guard's level (`DiskPageView`); its
        // words are `lowSentence`'s, with the largest caches measured.
        let space = DiskSpaceGuard.shared.space
        let sentence = space.map {
            DiskPageView.lowSentence(free: $0, level: DiskSpaceGuard.shared.level, thresholdGB: Settings.shared.diskLowSpaceGB, suggestions: page.suggestions)
        }
        check(
            "under the threshold: the banner, with what could go",
            DiskSpaceGuard.shared.level != .ok && sentence?.hasPrefix("Low disk") == true && !page.suggestions.isEmpty, sentence ?? "no space")

        // A cache's own command: asked, cancelled, then typed, never run (D-7).
        var typed: [ActivityTerminalRequest] = []
        app.activityTerminalRecorder = { typed.append($0) }
        page.selection = ["cache:npm"]
        check("c cleans the selected cache, asked first", page.press("c"))
        _ = await eventually(3) { self.window.attachedSheet != nil }
        check("the question says the command", sheetTexts().contains { $0.contains("npm cache clean --force") }, "\(sheetTexts())")
        check("…and that it is typed, not run", sheetTexts().contains { $0.contains("not run — press Return there") }, "\(sheetTexts())")
        await destroyingSheetChecks("cleaning the npm cache", action: "Type in a New Tab")
        check("cancelled: nothing typed", typed.isEmpty)
        check("c again asks again", page.press("c"))
        _ = await eventually(3) { self.window.attachedSheet != nil }
        check("Type in a New Tab", clickSheetButton("Type in a New Tab"))
        _ = await eventually(3) { !typed.isEmpty }
        check(
            "the command typed into a new tab, left for Return",
            typed.count == 1 && typed.first?.command == "npm cache clean --force" && typed.first?.run == false, "\(typed)")
        await diskCleanSelectedChecks(page: page)
        app.activityTerminalRecorder = nil
        app.toggleDiskPage(nil)
        _ = await eventually(3) { self.app.store.showingOverlay != .disk }
        if let repoTab = app.store.tabs.first(where: { app.diskCheckout(of: $0).map(DiskCensus.standard) == repoPath }) { app.store.select(repoTab) }
        app.toggleDiskPage(nil)
        _ = await eventually(3) { self.app.store.showingOverlay == .disk }

        // Folders: the scope's checkout or nothing — never the home unasked.
        check("3 is Folders", page.press("3") && page.section == .folders)
        check(
            "Folders scans nothing unasked, and never the home",
            page.scanned == nil && page.scanning == nil && page.root != home.standardizedFileURL.path, "root \(page.root ?? "none")")
        write("work/big/blob.bin", bytes: 3 * 1_048_576)
        write("work/repo/.git/HEAD", bytes: 64)
        write("work/repo/blob.bin", bytes: 2 * 1_048_576)
        write("work/keep/blob.bin", bytes: 2 * 1_048_576)
        let work = home.standardizedFileURL.appendingPathComponent("work").path
        page.scanFolder(work)
        let scanned = await eventually(30) { page.scanned != nil && page.scanning == nil }
        check("Folders scans the chosen folder", scanned, page.said ?? "")
        let big = work + "/big"
        let inside = work + "/repo"
        let keep = work + "/keep"
        check("its folders ranked by size on disk", page.rows(filter: "").contains { $0.id == "item:" + big }, "\(page.rows(filter: "").map(\.id))")
        await capture("folders")
        page.selection = ["item:" + inside]
        check("⌫ on a repository is refused", page.press("\u{7F}") && window.attachedSheet == nil)
        check("…and says why", page.keySaid?.contains("is a git repository") == true, page.keySaid ?? "")
        page.selection = ["item:" + big]
        check("⌫ on a folder: Move to Trash, asked", page.press("\u{7F}"))
        _ = await eventually(3) { self.window.attachedSheet != nil }
        check("the question names the folder", sheetTexts().contains { $0.contains("~/work/big") }, "\(sheetTexts())")
        await destroyingSheetChecks("moving a folder to the Trash", action: "Move to Trash")
        check("cancelled: it is still there", FileManager.default.fileExists(atPath: big))
        check("⌫ again asks again", page.press("\u{7F}"))
        _ = await eventually(3) { self.window.attachedSheet != nil }
        check("Move to Trash", clickSheetButton("Move to Trash"))
        let gone = await eventually(5) { !FileManager.default.fileExists(atPath: big) }
        check("confirmed: it went", gone)
        let trash = AppEnvironment.diskTrashDirectory
        check(
            "into the run's own Trash, never the person's",
            FileManager.default.fileExists(atPath: trash.appendingPathComponent("big/blob.bin").path),
            "\((try? FileManager.default.contentsOfDirectory(atPath: trash.path)) ?? [])")
        check("nothing else moved", FileManager.default.fileExists(atPath: inside + "/.git/HEAD") && FileManager.default.fileExists(atPath: keep + "/blob.bin"))
        _ = await eventually(3) { self.window.attachedSheet == nil }

        // Volume: the stand-in's figures, no snapshot read in a test run.
        check("4 is Volume", page.press("4") && page.section == .volume)
        check("its figures read", await eventually(5) { page.volume?.available == 5_000_000_000 }, "\(String(describing: page.volume))")
        check("no snapshot read in a test run", page.volume?.snapshots == nil)
        await capture("volume")
        TerminalWindowController.diskOpened = []
        page.openStorageSettings()
        check("Storage Settings recorded, not opened", TerminalWindowController.diskOpened.count == 1)

        await diskStageSixAChecks(page: page, repoPath: repoPath)

        // Hidden again: everything given back.
        page.section = .checkouts
        _ = await eventually(10) { !census.wanted(by: page.checkoutsOwner).isEmpty }
        app.toggleDiskPage(nil)
        check("⌥⌘V again closes it", await eventually(3) { self.app.store.showingOverlay != .disk && !page.isShown })
        check("hidden, its checkouts are given back", await eventually(3) { census.wanted(by: page.checkoutsOwner).isEmpty })

        // Activity's 4 and the sidebar's Disk: links here (D-1).
        app.toggleActivityPage(nil)
        _ = await eventually(3) { self.app.store.showingOverlay == .activity }
        check("Activity's 4 opens the Disk page", app.activityPage.press("4") && app.store.showingOverlay == .disk && page.scope == .mac)
        app.togglePage(.disk)
        DiskSpaceGuard.shared.override = nil
    }

    /// Several Tools rows at once: the right-click's verbs for the
    /// selection (a row outside it means that row alone), one question
    /// naming every row and what happens to it, cancelled, then the
    /// command typed into one new tab and left for Return and both folders
    /// moved — into the run's own Trash —, each row measured again.
    func diskCleanSelectedChecks(page: DiskPageModel) async {
        let home = AppEnvironment.diskHome.standardizedFileURL.path
        let gradle = home + "/.gradle/caches"
        let puppeteer = home + "/.cache/puppeteer"
        let listed = await eventually(20) { ["gradle", "puppeteer"].allSatisfy { id in page.caches.contains { $0.id == id && $0.state == .measured && ($0.bytes ?? 0) > 0 } } }
        check("the run's two folder caches measured", listed, "\(page.caches.map { "\($0.id) \($0.sizeText)" })")
        var typed: [ActivityTerminalRequest] = []
        app.activityTerminalRecorder = { typed.append($0) }
        page.selection = ["cache:npm", "cache:gradle", "cache:puppeteer"]
        let menu = ResourceVerbMenuItem.items(page.verbs(for: page.selection)).filter { !$0.isSeparatorItem }
        check("a right-click on the selection: Clean Selected (3)", menu.contains { $0.title.hasPrefix("Clean Selected (3)") && $0.isEnabled }, "\(menu.map(\.title))")
        check(
            "…Reveal in Finder and Copy Command for them",
            menu.contains { $0.title == "Reveal in Finder" && $0.isEnabled } && menu.contains { $0.title == "Copy Command" && $0.isEnabled }, "\(menu.map(\.title))")
        let dockerItem = menu.first { $0.title == "Clean Up on the Docker Page…" }
        check("…Docker's greyed, with why", dockerItem?.isEnabled == false && dockerItem?.toolTip == DiskPageModel.noDockerSelected, dockerItem?.toolTip ?? "none")
        check(
            "a right-click outside the selection means that row alone",
            ResourceTable<DiskListRow>.Coordinator.menuTargets(clicked: 2, selected: IndexSet([0, 1]), ids: ["cache:a", "cache:b", "cache:c"]) == ["cache:c"])

        check("c on several tools: Clean Selected, asked once", page.press("c"))
        _ = await eventually(5) { self.window.attachedSheet != nil }
        let words = sheetTexts().joined(separator: "\n")
        check("the question types the command, not run", words.contains("npm cache clean --force") && words.contains("not run — press Return there"), words)
        check("…moves both folders to the Trash", words.contains("~/.gradle/caches") && words.contains("~/.cache/puppeteer") && words.contains("Moved to the Trash"), words)
        check("…and says what could go", words.contains("could go."), words)
        await destroyingSheetChecks("cleaning several tools", action: "Type and Move to Trash")
        check("cancelled: nothing typed, nothing moved", typed.isEmpty && FileManager.default.fileExists(atPath: gradle) && FileManager.default.fileExists(atPath: puppeteer))

        check("⌫ on several tools asks the same", page.press("\u{7F}"))
        _ = await eventually(5) { self.window.attachedSheet != nil }
        check("Type and Move to Trash", clickSheetButton("Type and Move to Trash"))
        _ = await eventually(3) { !typed.isEmpty }
        check(
            "the command typed into one new tab, left for Return",
            typed.count == 1 && typed.first?.command == "npm cache clean --force" && typed.first?.run == false, "\(typed)")
        let gone = await eventually(10) { !FileManager.default.fileExists(atPath: gradle) && !FileManager.default.fileExists(atPath: puppeteer) }
        check("both folders went", gone)
        let trash = AppEnvironment.diskTrashDirectory
        check(
            "into the run's own Trash, never the person's",
            FileManager.default.fileExists(atPath: trash.appendingPathComponent("caches/modules-2/e2e.jar").path)
                && FileManager.default.fileExists(atPath: trash.appendingPathComponent("puppeteer/chrome/e2e.bin").path),
            "\((try? FileManager.default.contentsOfDirectory(atPath: trash.path)) ?? [])")
        check("the selection stays", page.selection == ["cache:npm", "cache:gradle", "cache:puppeteer"], "\(page.selection)")
        let remeasured = await eventually(10) {
            ["gradle", "puppeteer"].allSatisfy { id in page.caches.first { $0.id == id }.map { $0.state == .measured && ($0.bytes ?? 0) == 0 } ?? true }
        }
        check("the cleaned rows measured again", remeasured, "\(page.caches.map { "\($0.id) \($0.sizeText)" })")
        _ = await eventually(3) { self.window.attachedSheet == nil }
    }
}
#endif
