#if E2E
import AppKit
import Foundation

/// Stage 6 of docs/design/disk/analysis.md, in the `diskPage` scenario:
/// the treemap of one checkout — `m` on a checkout opens it in Folders
/// drawn as one canvas over the list, its tiles the list's rows, ← → to
/// the tile beside, nothing read for it — and the kept scan across
/// launches: what Checkouts read whole kept in the run's own support
/// folder, bytes by checkout and class, shown by a page of a new launch
/// (a new model, a census that has read nothing) with its age until that
/// census reads the checkout again.
extension E2ERunner {
    func diskStageSixAChecks(page: DiskPageModel, repoPath: String) async {
        let census = DiskCensus.shared
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }

        // The treemap: from Checkouts, `m` on a checkout.
        check("1 is Checkouts", page.press("1") && page.section == .checkouts)
        page.setScope(.mac)
        page.selection = ["checkout:" + repoPath]
        check("m on a checkout opens it in Folders with its treemap", page.press("m") && page.section == .folders && page.showsTreemap, page.keySaid ?? "")
        let drawn = await eventually(20) { page.treemapShown && page.root == repoPath }
        check("drawn once its checkout's reading is in", drawn, "root \(page.root ?? "none"), \(page.said ?? "")")
        let canvas = await eventually(10) { self.app.pages.view(.disk).flatMap { Self.accessibilityElement("disk.treemap", in: $0) } != nil }
        check("one canvas over the list", canvas)
        check("…and the list still under it", app.pages.view(.disk).flatMap { Self.accessibilityElement("disk.list", in: $0) } != nil)
        let tiles = page.treemapTiles()
        let rows = Set(page.items().map(\.id))
        check("its tiles are the list's rows", !tiles.isEmpty && tiles.allSatisfy { rows.contains($0.id) }, "\(tiles.map(\.id))")
        check("node_modules is a tile", tiles.contains { $0.id == "item:" + repoPath + "/node_modules" }, "\(tiles.map(\.id))")
        let walks = census.walks
        if let first = tiles.min(by: { $0.order < $1.order }) {
            page.selection = [first.id]
            let moved = page.fold(first.id, open: true) && page.selection != [first.id]
            check("→ selects the tile beside", moved || tiles.count == 1, "\(page.selection)")
        }
        check("m again hides it", page.press("m") && !page.treemapShown)
        check("m once more draws it", page.press("m") && page.treemapShown)
        check("the treemap read nothing", census.walks == walks, "\(census.walks) walks, \(walks) before")
        page.showsChanges = true
        check("not with Changes", !page.treemapShown)
        page.showsChanges = false
        check("m off for the rest", page.press("m") && !page.showsTreemap)

        // The kept scan: Checkouts read the repository whole; moving to
        // another section kept it.
        let file = DiskKept.file(in: AppEnvironment.diskScansDirectory)
        check("1 is Checkouts again", page.press("1") && page.section == .checkouts)
        _ = await eventually(20) { page.figures[repoPath].map { !$0.partial && !$0.stale && $0.kept == nil } ?? false }
        let read = page.figures[repoPath]
        check("2 leaves Checkouts", page.press("2") && page.section == .tools)
        let kept = await eventually(5) { DiskKept.load(from: file).contains { $0.path == repoPath } }
        check("its reading kept when Checkouts stopped following it", kept)
        check("in the run's own support folder", file.path.hasPrefix(AppEnvironment.supportDirectory.path), file.path)
        let text = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
        check("bytes by checkout and class: no folder's name below a class", text.contains(repoPath) && !text.contains("node_modules") && !text.contains("main.ts"))

        // The next launch: a page of its own, over a census that has read nothing.
        let next = DiskPageModel()
        let fresh = DiskCensus()
        next.census = fresh
        next.actions = page.actions
        next.section = .checkouts
        next.visible = true
        let shown = await eventually(10) { next.figures[repoPath]?.kept != nil || (next.figures[repoPath] != nil && fresh.walks > 0) }
        let shownKept = next.figures[repoPath]
        check("a new launch shows the last reading at once", shown && shownKept?.kept != nil, "\(String(describing: shownKept))")
        check("…its figures as read", shownKept?.build == read?.build && shownKept?.dependencies == read?.dependencies, "\(String(describing: shownKept)) \(String(describing: read))")
        check("…with its age said", next.keptNote?.contains("the last launch's readings") == true, next.keptNote ?? "")
        check(
            "…drawn in its row",
            next.rows(filter: "").contains { row in if case .checkout(let r) = row { r.path == repoPath && r.figures?.kept != nil } else { false } })
        let replaced = await eventually(20) { next.figures[repoPath].map { $0.kept == nil } ?? false }
        check("until a reading of this launch replaces it", replaced && fresh.walks > 0, "\(String(describing: next.figures[repoPath]))")
        next.visible = false
        check("hidden, the new page wants nothing", fresh.wanted(by: next.checkoutsOwner).isEmpty)
        check("back to Folders", page.press("3") && page.section == .folders)
    }
}
#endif
