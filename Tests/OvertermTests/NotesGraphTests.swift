import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

/// The graph: which notes are in it, which lines join them, and a layout
/// that keeps linked notes together.
final class NotesGraphTests: XCTestCase {
    private var index: NotesIndex {
        var index = NotesIndex()
        index.set("A.md", text: "[[B]] [[C]]", modified: Date())
        index.set("B.md", text: "[[A]] [[D]]", modified: Date())
        index.set("C.md", text: "", modified: Date())
        index.set("D.md", text: "[[Missing]]", modified: Date())
        index.set("Lonely.md", text: "", modified: Date())
        return index
    }

    func testTheWholeVaultAndAnOrphansOption() {
        let graph = NotesGraph.make(from: index)
        XCTAssertEqual(graph.nodes.map(\.path), ["A.md", "B.md", "C.md", "D.md", "Lonely.md"])
        // A–B once, though both link the other; no edge to a missing note.
        XCTAssertEqual(graph.edges.count, 3)
        XCTAssertEqual(graph.nodes.first { $0.path == "A.md" }?.degree, 2)
        XCTAssertEqual(NotesGraph.make(from: index, orphans: false).nodes.count, 4)
    }

    func testALocalGraphGoesAsFarAsAsked() {
        XCTAssertEqual(NotesGraph.make(from: index, center: "C.md", depth: 1).nodes.map(\.path), ["A.md", "C.md"])
        XCTAssertEqual(NotesGraph.make(from: index, center: "C.md", depth: 2).nodes.map(\.path), ["A.md", "B.md", "C.md"])
    }

    func testLinkedNotesLayOutCloserThanTheUnlinked() {
        let graph = NotesGraph.make(from: index)
        func distance(_ a: String, _ b: String) -> CGFloat {
            let p = graph.nodes.first { $0.path == a }!.position
            let q = graph.nodes.first { $0.path == b }!.position
            return hypot(p.x - q.x, p.y - q.y)
        }
        XCTAssertLessThan(distance("A.md", "B.md"), distance("C.md", "Lonely.md"))
        XCTAssertEqual(graph, NotesGraph.make(from: index), "the same vault lays out the same way")
    }

    /// NOTE-U9: notes not written yet as hollow nodes, found by name.
    func testNotesNotWrittenYetJoinWhenAsked() {
        XCTAssertFalse(NotesGraph.make(from: index).nodes.contains { $0.unwritten })
        let graph = NotesGraph.make(from: index, unwritten: true)
        let missing = graph.nodes.firstIndex { $0.unwritten }
        XCTAssertEqual(missing.map { graph.nodes[$0].name }, "Missing")
        XCTAssertEqual(missing.map { graph.nodes[$0].degree }, 1)
        XCTAssertTrue(graph.edges.contains { Set($0) == [missing!, graph.nodes.firstIndex { $0.path == "D.md" }!] })
        XCTAssertEqual(missing.map { graph.accessibilityLabel($0) }, "Missing, not written yet, 1 link")
        // Without orphans, the unlinked note goes; one not written yet is always linked.
        let linked = NotesGraph.make(from: index, orphans: false, unwritten: true)
        XCTAssertFalse(linked.nodes.contains { $0.path == "Lonely.md" })
        XCTAssertTrue(linked.nodes.contains { $0.unwritten })
    }

    /// NOTE-U9: the filter finds names — a name starting with it first,
    /// then the most linked — and the legend names the top-level folders.
    func testTheFilterFindsByNameAndTheLegendNamesFolders() {
        var vault = NotesIndex()
        vault.set("Work/Plan.md", text: "[[Planning]] [[Replan]]", modified: Date())
        vault.set("Work/Planning.md", text: "", modified: Date())
        vault.set("Home/Replan.md", text: "", modified: Date())
        vault.set("Top.md", text: "", modified: Date())
        let graph = NotesGraph.make(from: vault)
        func names(_ found: [Int]) -> [String] { found.map { graph.nodes[$0].name } }
        XCTAssertEqual(names(graph.matches("plan")), ["Plan", "Planning", "Replan"])
        XCTAssertEqual(names(graph.matches("  ")), [])
        XCTAssertEqual(names(graph.matches("plán")), ["Plan", "Planning", "Replan"], "accents aside")
        XCTAssertEqual(graph.folders(), ["Work", "Home"])
        XCTAssertEqual(graph.folders(limit: 1), ["Work"])
        XCTAssertEqual(graph.nodes.first { $0.path == "Top.md" }?.folder, "")
        let plan = graph.nodes.firstIndex { $0.path == "Work/Plan.md" }!
        XCTAssertEqual(graph.accessibilityLabel(plan), "Plan, in Work, 2 links")
        // VoiceOver's order: the note open, then the filter's, then the most linked; capped.
        let top = graph.nodes.firstIndex { $0.path == "Top.md" }!
        XCTAssertEqual(graph.spoken(current: "Top.md", matches: [], limit: 2), [top, plan])
        XCTAssertEqual(graph.spoken(current: nil, matches: graph.matches("replan")).first, graph.nodes.firstIndex { $0.path == "Home/Replan.md" })
        XCTAssertEqual(graph.spoken(current: nil, matches: []).count, graph.nodes.count)
        XCTAssertNotNil(graph.centre(of: [plan]))
        XCTAssertNil(graph.centre(of: []))
    }
}

extension NotesGraphTests {
    /// The vault on this Mac, if any, lays out in a moment.
    func testAVaultOnThisMacLaysOutQuickly() throws {
        guard let root = ObsidianVaults.known().first else { throw XCTSkip("No Obsidian vault on this Mac") }
        let index = NotesIndex.build(NotesVault(root: root))
        let start = Date()
        let graph = NotesGraph.make(from: index)
        XCTAssertEqual(graph.nodes.count, index.notes.count)
        XCTAssertLessThan(Date().timeIntervalSince(start), 3, "\(graph.nodes.count) notes")
    }
}
