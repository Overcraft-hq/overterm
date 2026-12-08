#if E2E
import AppKit
import Foundation

/// Activity ▸ Disk (`4`) over the run's own home (`AppEnvironment.diskHome`,
/// a folder of its support directory — never the user's): the section in
/// place of the list, its caches measured, the free space in the sidebar
/// and the low-disk banner from the guard's stand-in, a cache's Clean and
/// a Big Files folder's Move to Trash each asked on the shared sheet and
/// cancelled — nothing runs, nothing moves.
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

        // A cache's own command: asked with exactly what runs, Return on
        // Cancel; cancelled, nothing is typed into a tab.
        var typed: [ActivityTerminalRequest] = []
        app.activityTerminalRecorder = { typed.append($0) }
        disk.selection = ["cache:npm"]
        check("k cleans the selected cache, asked first", page.press("k"))
        _ = await eventually(3) { self.window.attachedSheet != nil }
        check("the question says the command", sheetTexts().contains { $0.contains("npm cache clean --force") }, "\(sheetTexts())")
        await destroyingSheetChecks("cleaning the npm cache", action: "Run in a New Tab")
        check("cancelled: nothing ran", typed.isEmpty)
        app.activityTerminalRecorder = nil

        // Big Files: the run's home scanned, a folder's Move to Trash asked
        // with its path and size, cancelled: still there.
        disk.part = .bigFiles
        disk.scan()
        let scanned = await eventually(30) { disk.scanned != nil && disk.scanning == nil }
        check("Big Files scans the run's own home", scanned, disk.said ?? "")
        let big = home.standardizedFileURL.appendingPathComponent("big").path
        check("its folders ranked by size on disk", disk.rows(filter: "").contains { $0.id == "item:" + big }, "\(disk.rows(filter: "").map(\.id))")
        disk.selection = ["item:" + big]
        check("k on a folder: Move to Trash, asked", page.press("k"))
        _ = await eventually(3) { self.window.attachedSheet != nil }
        check("the question names the folder", sheetTexts().contains { $0.contains("~/big") }, "\(sheetTexts())")
        await destroyingSheetChecks("moving a folder to the Trash", action: "Move to Trash")
        check("cancelled: it is still there", FileManager.default.fileExists(atPath: big))

        DiskSpaceGuard.shared.override = nil
        disk.part = .caches
        check("1 is Processes again", page.press("1") && page.section == .processes && !disk.visible)
    }
}
#endif
