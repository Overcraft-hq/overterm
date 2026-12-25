import Foundation
import XCTest

@testable import Overterm
@testable import OvertermDisk

/// Clean Selected (Disk ▸ Tools, several rows): the selection grouped
/// into one plan — commands typed, folders to the Trash, Docker's on its
/// page, the rest skipped —, its sizes summed, its greyed reasons, Copy
/// Command's text, the question's words, and the page's verbs and keys
/// over it. Rows made here, paths under a temporary folder; nothing runs,
/// nothing moves.
@MainActor
final class DiskCleanSelectedTests: XCTestCase {
    private let gb: Int64 = 1_000_000_000
    private let home = "/tmp/overterm-clean-selected"

    override func tearDown() async throws {
        AppEnvironment.defaults.removeObject(forKey: DiskPageModel.sectionKey)
    }

    private var go: DiskCacheRow {
        DiskCacheRow(
            entry: DiskCacheEntry(id: "go-build", name: "Go build cache", paths: [home + "/Library/Caches/go-build"], clean: .command("go clean -cache"), dryRun: "go clean -n -cache"),
            bytes: gb, state: .measured)
    }
    private var pnpm: DiskCacheRow {
        DiskCacheRow(
            entry: DiskCacheEntry(
                id: "pnpm", name: "pnpm store", paths: [home + "/Library/pnpm/store"], clean: .command("pnpm store prune"), note: "only what no project references goes",
                removesWhole: false), bytes: 3 * gb, state: .measured)
    }
    private var gradle: DiskCacheRow {
        DiskCacheRow(
            entry: DiskCacheEntry(
                id: "gradle", name: "Gradle caches", paths: [home + "/.gradle/caches"], clean: .trash([home + "/.gradle/caches"]),
                note: "dependencies download again on the next build"), bytes: gb / 2, state: .measured)
    }
    private var docker: DiskCacheRow {
        DiskCacheRow(entry: DiskCacheEntry(id: "docker-images", name: "Docker images", paths: [], clean: .docker), bytes: 2 * gb, state: .measured)
    }
    private var trash: DiskCacheRow {
        DiskCacheRow(entry: DiskCacheEntry(id: "trash", name: "Trash", paths: [home + "/.Trash"], clean: .none("emptied in Finder")), bytes: gb, state: .measured)
    }
    private var measuring: DiskCacheRow {
        DiskCacheRow(entry: DiskCacheEntry(id: "uv", name: "uv cache", paths: [home + "/.cache/uv"], clean: .command("uv cache clean")))
    }
    private var downloads: DiskCacheRow {
        DiskCacheRow(
            entry: DiskCacheEntry(id: DiskCaches.downloadsID, name: "Old installers in Downloads", paths: [], clean: .look("not read until you press Look in Downloads")),
            state: .measured)
    }

    // MARK: The plan

    func testTheSelectionIsGroupedEachRowAsItsOwnCleanWouldTakeIt() {
        let plan = DiskCleanPlan.make([go, pnpm, gradle, docker, trash, measuring, downloads])
        XCTAssertEqual(plan.count, 7)
        XCTAssertEqual(plan.typed.map(\.id), ["go-build", "pnpm"])
        XCTAssertEqual(plan.typed.map(\.line), ["go clean -n -cache", "pnpm store prune"], "Go's dry run first, as its own Clean types it")
        XCTAssertEqual(plan.typed.map(\.dryRun), [true, false])
        XCTAssertEqual(plan.line, "go clean -n -cache; pnpm store prune", "one line, as shown, never chained with &&")
        XCTAssertEqual(plan.moved.map(\.id), ["gradle"])
        XCTAssertEqual(plan.moved.first?.paths, [home + "/.gradle/caches"])
        XCTAssertEqual(plan.docker.map(\.id), ["docker-images"], "Docker's are not cleaned here")
        XCTAssertEqual(plan.skipped.map(\.id), ["trash", "uv", DiskCaches.downloadsID])
        XCTAssertEqual(plan.skipped.map(\.why), ["emptied in Finder", "still measuring", "not read yet — Look in Downloads first"])
        XCTAssertTrue(plan.acts)
        XCTAssertNil(plan.unavailable)
        XCTAssertEqual(plan.button, "Type and Move to Trash")
    }

    func testSizesAreSummedHonestly() {
        let plan = DiskCleanPlan.make([go, pnpm, gradle, docker, trash])
        XCTAssertEqual(plan.total, 3 * gb + gb / 2, "a dry run frees nothing; Docker's and the Trash's aren't cleaned here")
        XCTAssertEqual(plan.totalText, "up to " + DiskBytes.text(3 * gb + gb / 2), "pnpm keeps part: up to")
        XCTAssertEqual(plan.menuTitle, "Clean Selected (5) — up to \(DiskBytes.text(3 * gb + gb / 2))…")
        XCTAssertEqual(plan.trashTotal, gb / 2)

        var typedGo = go
        typedGo.dryRunTyped = true
        let whole = DiskCleanPlan.make([typedGo, gradle])
        XCTAssertEqual(whole.typed.first?.line, "go clean -cache", "its dry run typed: the command itself next")
        XCTAssertEqual(whole.total, gb + gb / 2)
        XCTAssertEqual(whole.totalText, DiskBytes.text(gb + gb / 2))

        var partial = gradle
        partial.partial = true
        let atLeast = DiskCleanPlan.make([partial])
        XCTAssertNil(atLeast.trashTotal, "not all read: no total for the Trash")
        XCTAssertNil(atLeast.totalText)
        XCTAssertEqual(atLeast.menuTitle, "Clean Selected (1)…")
        XCTAssertEqual(DiskCleanPlan.make([typedGo, partial]).totalText, "at least " + DiskBytes.text(gb))
    }

    func testCleanSelectedIsGreyedWithWhy() {
        XCTAssertEqual(DiskCleanPlan.make([docker]).unavailable, "Docker's are cleaned on the Docker page: Clean Up on the Docker Page…")
        XCTAssertEqual(DiskCleanPlan.make([trash]).unavailable, "Nothing to clean: Trash — emptied in Finder")
        XCTAssertEqual(
            DiskCleanPlan.make([trash, docker, downloads]).unavailable,
            "Nothing to clean here: Docker's are cleaned on the Docker page; the rest have nothing Overterm cleans")
        let busy = DiskCleanPlan.make([gradle], refused: ["gradle": "a terraform run is using it"])
        XCTAssertEqual(busy.skipped.map(\.why), ["a terraform run is using it"], "a source's busy keeps its row out, said")
        XCTAssertFalse(busy.acts)
    }

    func testCopyCommandIsTheCommandsALineEach() {
        XCTAssertEqual(DiskCleanPlan.commands([go, gradle, pnpm]), "go clean -cache\npnpm store prune", "the commands themselves, never their dry runs")
        XCTAssertNil(DiskCleanPlan.commands([gradle, docker]))
    }

    func testTheQuestionSaysEveryRowWhatHappensAndTheTotal() {
        let plan = DiskCleanPlan.make([go, pnpm, gradle, docker, trash])
        let words = plan.detail(home: home, leftOut: ["~/x: something runs in it"])
        for expected in [
            "not run — press Return there", "go clean -n -cache; pnpm store prune", "each runs whether the one before it failed or not",
            "Go build cache — its dry run: lists what would go, removes nothing", "pnpm store — up to \(DiskBytes.text(3 * gb)) — then: only what no project references goes",
            "Moved to the Trash", "Gradle caches — \(DiskBytes.text(gb / 2))", "~/.gradle/caches", "Not cleaned here", "Docker images — \(DiskBytes.text(2 * gb))",
            "Skipped — nothing to clean:", "Trash — emptied in Finder", "Together up to \(DiskBytes.text(3 * gb + gb / 2)) could go.", "Nothing is deleted here.",
            "Left out, read just now:\n~/x: something runs in it",
        ] {
            XCTAssertTrue(words.contains(expected), "\(expected)\n---\n\(words)")
        }
        XCTAssertEqual(plan.title, "Clean 5 selected tools?")
        XCTAssertEqual(DiskCleanPlan.make([go]).button, "Type in a New Tab")
        XCTAssertEqual(DiskCleanPlan.make([gradle]).button, "Move to Trash")
    }

    func testWhatIsRefusedJustNowLeavesTheTrashsPart() {
        let two = DiskCacheRow(
            entry: DiskCacheEntry(id: "xcode-derived", name: "Xcode DerivedData", paths: [], clean: .trash([home + "/a", home + "/b"])), bytes: gb, state: .measured)
        let plan = DiskCleanPlan.make([gradle, two]).excluding([home + "/.gradle/caches": "something runs in it", home + "/a": "mounted"])
        XCTAssertEqual(plan.moved.map(\.paths), [[home + "/b"]])
        XCTAssertNil(plan.moved.first?.bytes, "part of it left: no longer measured whole")
        XCTAssertEqual(plan.skipped.map(\.id), ["gradle"])
        XCTAssertEqual(plan.skipped.first?.why, "something runs in it")
    }

    // MARK: The page

    func testTheMenuOfSeveralToolsAndItsKeysGoThroughOnePlan() {
        let disk = DiskPageModel()
        disk.section = .tools
        disk.setCachesForTesting([go, pnpm, gradle, docker, trash])
        var asked: [(DiskCleanPlan, DiskTrashRequest?)] = []
        var typedNow: (@MainActor () -> Void)?
        var movedNow: (@MainActor ([String]) -> Void)?
        disk.actions.cleanSelected = { plan, request, typed, moved in
            asked.append((plan, request))
            typedNow = typed
            movedNow = moved
        }
        var copied: [String] = []
        disk.actions.copy = { copied.append($0) }
        var revealed: [[String]] = []
        disk.actions.revealPaths = { revealed.append($0) }

        // One row: its own verbs, as before.
        XCTAssertEqual(disk.verbs(for: ["cache:pnpm"]).first?.title, "Clean in a New Tab…")

        disk.selection = ["cache:go-build", "cache:pnpm", "cache:gradle"]
        let verbs = disk.verbs(for: disk.selection)
        XCTAssertEqual(
            verbs.map(\.title), ["Clean Selected (3) — up to \(DiskBytes.text(3 * gb + gb / 2))…", "Reveal in Finder", "Copy Commands", "Clean Up on the Docker Page…", "Measure Selected Again"])
        XCTAssertEqual(verbs.first { $0.title.hasPrefix("Clean Up") }?.unavailable, DiskPageModel.noDockerSelected)
        verbs.first { $0.title == "Copy Commands" }?.perform()
        XCTAssertEqual(copied, ["pnpm store prune\ngo clean -cache"], "in the list's order: largest first")
        verbs.first { $0.title == "Reveal in Finder" }?.perform()
        XCTAssertEqual(revealed, [[home + "/Library/pnpm/store", home + "/Library/Caches/go-build", home + "/.gradle/caches"]])

        guard case .success = disk.press(.clean) else { return XCTFail("c: Clean Selected, asked") }
        XCTAssertEqual(asked.count, 1, "one question")
        XCTAssertEqual(asked.first?.0.line, "pnpm store prune; go clean -n -cache")
        XCTAssertEqual(asked.first?.1?.items.map(\.path), [home + "/.gradle/caches"])
        XCTAssertEqual(asked.first?.1?.total, gb / 2)
        guard case .success = disk.press(.trash) else { return XCTFail("⌫ on several tools: the same Clean Selected") }
        XCTAssertEqual(asked.count, 2)

        typedNow?()
        XCTAssertTrue(disk.caches.first { $0.id == "go-build" }?.dryRunTyped == true, "Go's dry run typed: the command itself next")
        XCTAssertEqual(disk.caches.first { $0.id == "pnpm" }?.state, .ranInTab)
        XCTAssertTrue(disk.said?.contains("typed in a new tab, not run") == true, disk.said ?? "")
        movedNow?([home + "/.gradle/caches"])
        XCTAssertTrue(disk.said?.contains("1 item moved to the Trash") == true, disk.said ?? "")
        XCTAssertEqual(disk.selection, ["cache:go-build", "cache:pnpm", "cache:gradle"], "the selection stays")

        // Nothing it can clean: greyed, and the key says why.
        disk.selection = ["cache:docker-images", "cache:trash"]
        let greyed = disk.verbs(for: disk.selection)
        XCTAssertNotNil(greyed.first?.unavailable)
        XCTAssertEqual(greyed.first { $0.title == "Copy Command" }?.unavailable, DiskPageModel.noCommandSelected)
        XCTAssertNil(greyed.first { $0.title.hasPrefix("Clean Up") }?.unavailable)
        guard case .failure(let refusal) = disk.press(.clean) else { return XCTFail("nothing to clean: refused") }
        XCTAssertEqual(refusal.why, greyed.first?.unavailable)
        XCTAssertEqual(asked.count, 2, "nothing asked")

        XCTAssertEqual(disk.selectedVerbs()?.subject, "2 selected tools", "⌘K offers the same verbs")
    }

    func testARightClickOutsideTheSelectionMeansThatRowAlone() {
        let ids = ["cache:a", "cache:b", "cache:c"]
        XCTAssertEqual(ResourceTable<DiskListRow>.Coordinator.menuTargets(clicked: 1, selected: IndexSet([0, 1]), ids: ids), ["cache:a", "cache:b"])
        XCTAssertEqual(ResourceTable<DiskListRow>.Coordinator.menuTargets(clicked: 2, selected: IndexSet([0, 1]), ids: ids), ["cache:c"])
    }
}
