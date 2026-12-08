#if E2E
import AppKit
import Foundation

/// Activity ▸ Disk (`4`) over the run's own home (`AppEnvironment.diskHome`,
/// a folder of its support directory — never the user's): the section in
/// place of the list, its caches measured, the free space in the sidebar
/// and the low-disk banner from the guard's stand-in; Downloads unread; a
/// cache's Clean asked, cancelled, then typed into a tab and left for
/// Return; Big Files scanning nothing unasked; a repository's Move to
/// Trash refused with why; a plain folder's asked, cancelled, then moved —
/// into the run's own Trash (`DiskGate`), nothing else moved.
extension E2ERunner {
    package func activityDiskChecks() async {
        let page = app.activityPage
        let disk = page.disk
        let home = AppEnvironment.diskHome
        func write(_ relative: String, bytes: Int) {
            let url = home.appendingPathComponent(relative)
            try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? Data(count: bytes).write(to: url)
        }
        write(".npm/_cacache/index-v5/e2e", bytes: 64 * 1_024)
        write("Library/Developer/Xcode/DerivedData/E2E-abc/Build/x.o", bytes: 2 * 1_048_576)
        write("big/blob.bin", bytes: 3 * 1_048_576)
        // Under the 10 GB default: the guard says so — a stand-in, as an
        // isolated run reads no volume.
        DiskSpaceGuard.shared.override = DiskSpace(free: 5_000_000_000, total: 500_000_000_000)

        check("4 is Disk", page.press("4") && page.section == .disk)
        check("it reads only while it is the section on screen", disk.visible)
        let drawn = await eventually(5) { self.app.pages.view(.activity).flatMap { Self.accessibilityElement("activity.disk", in: $0) } != nil }
        check("drawn in place of the processes' list", drawn)
        disk.part = .caches
        let measured = await eventually(20) {
            ["npm", "xcode-derived"].allSatisfy { id in disk.caches.contains { $0.id == id && $0.state == .measured && ($0.bytes ?? 0) > 0 } }
        }
        check("the run's own caches measured: npm's and DerivedData", measured, "\(disk.caches.map { "\($0.id) \($0.sizeText)" })")
        check(
            "nothing of the user's home is listed",
            disk.caches.allSatisfy { $0.entry.paths.allSatisfy { $0.hasPrefix(home.standardizedFileURL.path) } }, "\(disk.caches.flatMap(\.entry.paths))")
        let view = app.pages.view(.activity)
        // The row is a Button: SwiftUI makes its label one element, so the
        // free space is read in the Disk button's own words, as VoiceOver
        // says them ("Disk, 5 GB"), never from the Text inside it.
        let free = DiskBytes.text(5_000_000_000)
        let diskRow = view.flatMap { Self.accessibilityElement("activity.section.disk", in: $0)?.text } ?? ""
        check("the sidebar says the free space beside Disk", diskRow.contains("Disk") && diskRow.contains(free), "\"\(diskRow)\", wanted \(free)")
        check(
            "under the threshold: the banner, with what could go",
            view.flatMap { Self.accessibilityElement("activity.disk.low", in: $0) } != nil
                && DiskSpaceGuard.shared.level != .ok)
        check("and the rail's Activity button says so", DiskSpaceGuard.shared.warning?.hasPrefix("Low disk") == true)

        // Downloads: its row is there, unread — opening Caches asks macOS nothing.
        check(
            "Downloads is listed only when its row is pressed",
            disk.caches.contains { row in
                if case .look = row.entry.clean { return row.id == DiskCaches.downloadsID && row.entry.paths.isEmpty }
                return false
            }, "\(disk.caches.map { "\($0.id) \($0.entry.clean)" })")

        // A cache's own command: asked with exactly what is typed, Return
        // on Cancel; cancelled, nothing is typed; confirmed, it is typed
        // into a new tab and left for Return — never run (D-7).
        var typed: [ActivityTerminalRequest] = []
        app.activityTerminalRecorder = { typed.append($0) }
        disk.selection = ["cache:npm"]
        check("k cleans the selected cache, asked first", page.press("k"))
        _ = await eventually(3) { self.window.attachedSheet != nil }
        check("the question says the command", sheetTexts().contains { $0.contains("npm cache clean --force") }, "\(sheetTexts())")
        check("…and that it is typed, not run", sheetTexts().contains { $0.contains("not run — press Return there") }, "\(sheetTexts())")
        await destroyingSheetChecks("cleaning the npm cache", action: "Type in a New Tab")
        check("cancelled: nothing typed", typed.isEmpty)
        check("k again asks again", page.press("k"))
        _ = await eventually(3) { self.window.attachedSheet != nil }
        check("Type in a New Tab", clickSheetButton("Type in a New Tab"))
        _ = await eventually(3) { !typed.isEmpty }
        check(
            "the command typed into a new tab, left for Return",
            typed.count == 1 && typed.first?.command == "npm cache clean --force" && typed.first?.run == false, "\(typed)")
        app.activityTerminalRecorder = nil

        // Big Files: the tab's checkout or nothing — never the home unasked.
        disk.part = .bigFiles
        check(
            "Big Files scans nothing unasked, and never the home",
            disk.scanned == nil && disk.scanning == nil && disk.root != home.standardizedFileURL.path, "root \(disk.root ?? "none")")

        // A folder of the run's home scanned: a repository refused with
        // why, a plain folder asked, cancelled, then moved — into the
        // run's own Trash, and nothing else moved.
        write("work/big/blob.bin", bytes: 3 * 1_048_576)
        write("work/repo/.git/HEAD", bytes: 64)
        write("work/repo/blob.bin", bytes: 2 * 1_048_576)
        write("work/keep/blob.bin", bytes: 2 * 1_048_576)
        let work = home.standardizedFileURL.appendingPathComponent("work").path
        disk.scanFolder(work)
        let scanned = await eventually(30) { disk.scanned != nil && disk.scanning == nil }
        check("Big Files scans the chosen folder", scanned, disk.said ?? "")
        let big = work + "/big"
        let repo = work + "/repo"
        let keep = work + "/keep"
        check("its folders ranked by size on disk", disk.rows(filter: "").contains { $0.id == "item:" + big }, "\(disk.rows(filter: "").map(\.id))")
        disk.selection = ["item:" + repo]
        check("k on a repository is refused", page.press("k") && window.attachedSheet == nil)
        check("…and says why", page.keySaid?.contains("is a git repository") == true, page.keySaid ?? "")
        disk.selection = ["item:" + big]
        check("k on a folder: Move to Trash, asked", page.press("k"))
        _ = await eventually(3) { self.window.attachedSheet != nil }
        check("the question names the folder", sheetTexts().contains { $0.contains("~/work/big") }, "\(sheetTexts())")
        check("…says what it is not", sheetTexts().contains { $0.contains("does not know what this is") }, "\(sheetTexts())")
        await destroyingSheetChecks("moving a folder to the Trash", action: "Move to Trash")
        check("cancelled: it is still there", FileManager.default.fileExists(atPath: big))
        check("k again asks again", page.press("k"))
        _ = await eventually(3) { self.window.attachedSheet != nil }
        check("Move to Trash", clickSheetButton("Move to Trash"))
        let gone = await eventually(5) { !FileManager.default.fileExists(atPath: big) }
        check("confirmed: it went", gone)
        let trash = AppEnvironment.diskTrashDirectory
        check(
            "into the run's own Trash, never the person's",
            FileManager.default.fileExists(atPath: trash.appendingPathComponent("big/blob.bin").path),
            "\((try? FileManager.default.contentsOfDirectory(atPath: trash.path)) ?? [])")
        check("nothing else moved", FileManager.default.fileExists(atPath: repo + "/.git/HEAD") && FileManager.default.fileExists(atPath: keep + "/blob.bin"))
        check(
            "the list follows without a scan", await eventually(3) { !disk.rows(filter: "").contains { $0.id == "item:" + big } },
            "\(disk.rows(filter: "").map(\.id))")
        _ = await eventually(3) { self.window.attachedSheet == nil }

        DiskSpaceGuard.shared.override = nil
        disk.part = .caches
        check("1 is Processes again", page.press("1") && page.section == .processes && !disk.visible)
    }
}
#endif
