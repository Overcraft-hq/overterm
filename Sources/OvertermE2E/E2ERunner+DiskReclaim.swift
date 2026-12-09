#if E2E
import AppKit
import Foundation

/// Move to Trash by rule (docs/design/disk/analysis.md, stage 3; 6.4, 6.6,
/// 6.8) over a checkout of the run's own (`AppEnvironment.diskHome`): in
/// Folders, a folder git tracks a file in is not offered, nor one no rule
/// recognises; one a tab's shell runs in is greyed with the process named,
/// then offered once nothing runs there; ⌫ on Dependencies asks the review's
/// question — its class and how it comes back, the Trash said, the
/// checkout's name typed since a tab is open on it — and is cancelled;
/// `x` ticks two folders, ⌫ reviews them with Frees over their union
/// (a file hard-linked between them freed only when both go), "2 folders"
/// typed, and only they go — into the run's own Trash, nothing else moved.
extension E2ERunner {
    package func diskReclaimScenario() async {
        await waitForPrompt()
        let page = app.diskPage
        let home = AppEnvironment.diskHome
        let repo = home.standardizedFileURL.appendingPathComponent("projects/shop")
        func write(_ relative: String, bytes: Int) {
            let url = repo.appendingPathComponent(relative)
            try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            var data = Data(count: bytes)
            if bytes > 0 { data.withUnsafeMutableBytes { arc4random_buf($0.baseAddress!, bytes) } }
            try? data.write(to: url)
        }
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? Data("{}".utf8).write(to: repo.appendingPathComponent("package.json"))
        try? Data("node_modules\ndist\nout\n.next\n".utf8).write(to: repo.appendingPathComponent(".gitignore"))
        write("src/app.ts", bytes: 1_100_000)
        write("node_modules/pkg/index.js", bytes: 1_200_000)
        write("node_modules/pkg/shared.bin", bytes: 1_400_000)
        write("dist/app.js", bytes: 1_300_000)
        // One file in both: Frees of the two is more than the sum of theirs.
        _ = link(repo.appendingPathComponent("node_modules/pkg/shared.bin").path, repo.appendingPathComponent("dist/shared.bin").path)
        write("out/kept.js", bytes: 1_100_000)
        write("assets/blob.bin", bytes: 1_100_000)
        write(".next/cache/a.bin", bytes: 1_300_000)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        try? await git(["add", "package.json", ".gitignore", "src"], in: repo)
        try? await git(["add", "-f", "out/kept.js"], in: repo)
        try? await git(["commit", "-q", "-m", "init"], in: repo)
        let top = DiskCensus.standard(FileTreeModel.realPath(repo))
        func path(_ relative: String) -> String { top + "/" + relative }
        app.newTab(in: repo)
        // A tab whose shell runs in .next.
        let busy = app.newTab(in: URL(fileURLWithPath: path(".next")), environment: [:], kubePin: nil)
        await eventually(10) { busy?.terminal.shellReportedAt != nil }

        app.toggleDiskPage(nil)
        check("⌥⌘V opens the Disk page", await eventually(3) { self.app.store.showingOverlay == .disk && page.isShown })
        check("3 is Folders", page.press("3") && page.section == .folders)
        page.scanFolder(top)
        let classed = await eventually(30) {
            let items = page.items()
            return items.contains { $0.path == path("node_modules") && $0.diskClass == .dependencies }
                && items.contains { $0.path == path("dist") && $0.diskClass == .build }
        }
        check("the checkout scanned and classed", classed, "\(page.items().map { "\($0.name) \(String(describing: $0.diskClass))" })")
        func refused(_ relative: String, _ part: String, _ what: String) async {
            page.selection = ["item:" + path(relative)]
            await pause(0.3)
            check("⌫ on \(what) is not offered", page.press("\u{7F}") && window.attachedSheet == nil)
            check("…and says why", page.keySaid?.contains(part) == true, page.keySaid ?? "nil")
        }
        await refused("out", "Git tracks files", "a folder git tracks a file in")
        await refused("src", "Git tracks files", "a folder of the checkout's source")
        await refused("assets", "No rule recognises", "a folder no rule recognises")
        check("x on it doesn't tick it", page.press("x") && page.ticked.isEmpty)

        // What runs in it: greyed, named; offered once nothing does.
        page.selection = ["item:" + path(".next")]
        let read = await eventually(10) { page.liveFacts[path(".next")] != nil }
        check("what runs in .next read for the selection", read)
        let greyed = page.verbs(for: page.selection).first { $0.title == "Move to Trash…" }?.unavailable
        check("a shell runs in .next: Move to Trash greyed with it named", greyed?.contains("runs in it") == true && greyed?.contains("Show in Activity") == true, greyed ?? "nil")
        check("⌫ on it says so", page.press("\u{7F}") && window.attachedSheet == nil && page.keySaid?.contains("runs in it") == true, page.keySaid ?? "")
        busy?.terminal.insertText("cd ..")
        busy?.terminal.pressReturn()
        var quiet = false
        for _ in 0..<10 where !quiet {
            page.readLiveAgain()
            _ = await eventually(5) { page.liveFacts[path(".next")] != nil }
            quiet = page.verbs(for: page.selection).first { $0.title == "Move to Trash…" }?.unavailable == nil
            if !quiet { await pause(0.5) }
        }
        check("once nothing runs there, it is offered", quiet, page.verbs(for: page.selection).first { $0.title == "Move to Trash…" }?.unavailable ?? "")

        // Stage 6: Delete Permanently… — Build output alone, asked more strongly, its name typed.
        await diskDeleteChecks(page: page, path: path)

        // ⌫ on Dependencies: the question, then Cancel.
        page.selection = ["item:" + path("node_modules")]
        _ = await eventually(10) { page.liveFacts[path("node_modules")] != nil }
        check("⌫ on node_modules asks", page.press("\u{7F}"))
        _ = await eventually(10) { self.window.attachedSheet != nil }
        let texts = sheetTexts()
        check("the question names the folder", texts.contains { $0.contains("~/projects/shop/node_modules") }, "\(texts)")
        check("…says what it is and how it comes back", texts.contains { $0.contains("Dependencies — they come back by") }, "\(texts)")
        check("…and that nothing is freed until the Trash is emptied", texts.contains { $0.contains("until it is emptied") }, "\(texts)")
        check("a tab is open on its checkout: its name typed", diskTypedField() != nil && texts.contains { $0.contains("shop") })
        await destroyingSheetChecks("moving node_modules to the Trash", action: "Move to Trash")
        check("cancelled: it is still there", FileManager.default.fileExists(atPath: path("node_modules/pkg/index.js")))

        // x ticks two; ⌫ reviews them together.
        page.selection = ["item:" + path("node_modules"), "item:" + path("dist")]
        _ = await eventually(10) { page.liveFacts[path("dist")] != nil && page.liveFacts[path("node_modules")] != nil }
        check("x ticks both", page.press("x") && page.ticked.count == 2, page.keySaid ?? "")
        check("the footer says them", page.tickedSummary?.hasPrefix("2 ticked") == true, page.tickedSummary ?? "")
        let rows = page.ticked
        let union = page.scanned.flatMap { DiskReview.frees(rows, tables: [$0.root.path: $0.shared]) }
        let sum = rows.compactMap(\.frees).reduce(0, +)
        check("the union frees more than the sum of their Frees", (union ?? 0) > sum, "union \(String(describing: union)), sum \(sum)")
        check("⌫ reviews them", page.press("\u{7F}"))
        _ = await eventually(10) { self.window.attachedSheet != nil }
        let review = sheetTexts()
        check("the review lists both", review.contains { $0.contains("~/projects/shop/dist") && $0.contains("~/projects/shop/node_modules") }, "\(review)")
        check(
            "the totals: Frees over the union",
            review.contains { $0.contains("2 folders in 1 checkout") && $0.contains("frees about \(DiskBytes.text(union ?? -1))") }, "\(review)")
        let field = diskTypedField()
        check("“2 folders” to type", field != nil && review.contains { $0.contains("2 folders") })
        check("Move to Trash takes no Return until it is typed", key(of: "Move to Trash") == "", "\(sheetButtons)")
        field?.stringValue = "2 folders"
        if let field { (field.delegate as? DestructiveKeys)?.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: field)) }
        check("Move to Trash", clickSheetButton("Move to Trash"))
        let gone = await eventually(15) { !FileManager.default.fileExists(atPath: path("dist")) && !FileManager.default.fileExists(atPath: path("node_modules")) }
        check("confirmed: both went", gone)
        let trash = AppEnvironment.diskTrashDirectory.path
        let trashed = (try? FileManager.default.contentsOfDirectory(atPath: trash)) ?? []
        check(
            "into the run's own Trash, never the person's",
            trashed.contains { $0.hasPrefix("dist") } && trashed.contains { $0.hasPrefix("node_modules") }, "\(trashed)")
        check(
            "nothing else moved",
            ["out/kept.js", "src/app.ts", "assets/blob.bin", "package.json", ".git/HEAD"].allSatisfy { FileManager.default.fileExists(atPath: path($0)) })
        check("the rows left the list, the ticks with them", await eventually(5) { page.ticked.isEmpty && !page.items().contains { $0.path == path("dist") } })
        check("said under the list", page.said?.contains("moved to the Trash") == true, page.said ?? "")
        _ = await eventually(3) { self.window.attachedSheet == nil }
        app.toggleDiskPage(nil)
    }

    /// The permanent delete (stage 6): greyed on Dependencies and Source
    /// with why; on `.next` (Build output) the question says it can't be
    /// undone and how it comes back, its Delete takes no Return and no
    /// click until “.next” is typed, Cancel keeps it; typed and pressed,
    /// it is gone — not in the run's Trash —, and said.
    private func diskDeleteChecks(page: DiskPageModel, path: (String) -> String) async {
        func deleteVerb(_ relative: String) async -> ResourceVerb? {
            page.selection = ["item:" + path(relative)]
            _ = await eventually(10) { page.liveFacts[path(relative)] != nil }
            return page.verbs(for: page.selection).first { $0.title == DiskPageModel.deleteTitle }
        }
        let deps = await deleteVerb("node_modules")
        check("Delete Permanently… greyed on Dependencies, saying why", deps?.unavailable?.contains("only with the network") == true, deps?.unavailable ?? "no verb")
        let source = await deleteVerb("src")
        check("…and on source", source?.unavailable != nil, source?.unavailable ?? "no verb")
        guard let verb = await deleteVerb(".next") else { return check("Delete Permanently… on .next", false) }
        check("offered on build output", verb.unavailable == nil, verb.unavailable ?? "")
        verb.perform()
        _ = await eventually(10) { self.window.attachedSheet != nil }
        let texts = sheetTexts()
        check("the question names the folder", texts.contains { $0.contains("~/projects/shop/.next") }, "\(texts)")
        check("…says nothing undoes it", texts.contains { $0.contains("nothing undoes this") && $0.contains("does not go to the Trash") }, "\(texts)")
        check("…and that a build brings it back", texts.contains { $0.contains("next build") }, "\(texts)")
        check("its name to type", diskTypedField() != nil)
        await destroyingSheetChecks("deleting .next permanently", action: DiskDeleteCheck.button)
        check("cancelled: it is still there", FileManager.default.fileExists(atPath: path(".next/cache/a.bin")))
        let trashBefore = (try? FileManager.default.contentsOfDirectory(atPath: AppEnvironment.diskTrashDirectory.path)) ?? []
        guard let again = await deleteVerb(".next") else { return check("asked again", false) }
        again.perform()
        _ = await eventually(10) { self.window.attachedSheet != nil }
        let field = diskTypedField()
        check("Delete Permanently takes no Return until it is typed", key(of: DiskDeleteCheck.button) == "", "\(sheetButtons)")
        field?.stringValue = ".next"
        if let field { (field.delegate as? DestructiveKeys)?.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: field)) }
        check("Delete Permanently", clickSheetButton(DiskDeleteCheck.button))
        check("confirmed: .next is gone", await eventually(15) { !FileManager.default.fileExists(atPath: path(".next")) })
        let trashAfter = (try? FileManager.default.contentsOfDirectory(atPath: AppEnvironment.diskTrashDirectory.path)) ?? []
        check("deleted, not moved to any Trash", Set(trashAfter) == Set(trashBefore), "\(trashAfter)")
        check("nothing beside it touched", ["src/app.ts", "node_modules/pkg/index.js", "dist/app.js", "out/kept.js", ".git/HEAD"].allSatisfy { FileManager.default.fileExists(atPath: path($0)) })
        check("said under the list", await eventually(5) { page.said?.contains("deleted permanently") == true }, page.said ?? "")
        check("its row left the list", !page.items().contains { $0.path == path(".next") })
        _ = await eventually(3) { self.window.attachedSheet == nil }
    }

    private func diskTypedField() -> NSTextField? {
        Self.find(NSTextField.self, in: window.attachedSheet?.contentView) { $0.accessibilityIdentifier() == WriteConfirmation.typedNameField }
    }
}
#endif
