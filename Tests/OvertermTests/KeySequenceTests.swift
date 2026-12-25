import AppKit
import XCTest

@testable import Overterm

/// Two keys, one after the other, in keybindings.json: beside the single
/// keys, never in their place.
@MainActor
final class KeySequenceTests: XCTestCase {
    private var directory: URL!

    override func setUp() {
        super.setUp()
        directory = FileManager.default.temporaryDirectory.appendingPathComponent("key-sequences-\(UUID().uuidString)")
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    override func tearDown() {
        try? FileManager.default.removeItem(at: directory)
        super.tearDown()
    }

    private func keys(_ entries: [(String, String)]) -> Keybindings {
        let url = directory.appendingPathComponent("keybindings.json")
        try? Keybindings.text(of: entries.map { .init(key: $0.0, command: $0.1) }).write(to: url, atomically: true, encoding: .utf8)
        return Keybindings(url: url, ghosttyDefault: { _ in nil }, watch: false)
    }

    func testTwoKeysAreRead() {
        XCTAssertEqual(KeySequence("cmd+j cmd+t")?.display, "⌘J ⌘T")
        XCTAssertEqual(KeySequence("  Cmd+J   t ")?.text, "cmd+j t")
        for text in ["cmd+j", "cmd+j t x", "cmd+j nokey", "", "cmd+ t"] { XCTAssertNil(KeySequence(text), text) }
        XCTAssertNotNil(KeySequence("j t")?.refusal)
        XCTAssertNotNil(KeySequence("cmd+j escape")?.refusal)
        XCTAssertNil(KeySequence("f5 t")?.refusal)
    }

    func testASequenceIsBesideTheSingleKey() throws {
        let command = try XCTUnwrap(KeyCommands.byID["tabs.new"])
        let plain = keys([])
        let bound = keys([("cmd+j t", "tabs.new")])
        XCTAssertEqual(bound.problems + bound.sequenceProblems, [])
        XCTAssertEqual(bound.sequences.map(\.command), ["tabs.new"])
        XCTAssertEqual(bound.key(for: command), plain.key(for: command))
        XCTAssertFalse(bound.isChanged(command))
        XCTAssertEqual(bound.ghosttyLines, plain.ghosttyLines)
        // Its single key changed: the two steps stay.
        bound.set(command, to: KeyCombo("ctrl+cmd+f9"))
        XCTAssertEqual(bound.key(for: command)?.text, "ctrl+cmd+f9")
        XCTAssertEqual(bound.sequences.map(\.sequence.text), ["cmd+j t"])
        // Said where the command has no key of its own.
        let bestFit = try XCTUnwrap(KeyCommands.byID["splits.bestFit"])
        XCTAssertEqual(keys([("cmd+j b", "splits.bestFit")]).display(for: bestFit), "⌘J B")
        XCTAssertEqual(keys([("cmd+j t", "tabs.new"), ("cmd+j t", "-tabs.new")]).sequences, [])
    }

    /// ⌘K is the palette's: it keeps it, and the sequence is off and said.
    func testAFirstKeyThatIsSomebodysIsAConflict() {
        let taken = keys([("cmd+k cmd+t", "tabs.new")])
        XCTAssertEqual(taken.sequences, [])
        XCTAssertEqual(taken.sequenceProblems.count, 1)
        XCTAssertTrue(taken.sequenceProblems[0].contains("⌘K"), taken.sequenceProblems[0])
        // The palette moved away: ⌘K is free to begin with.
        XCTAssertEqual(keys([("cmd+k cmd+t", "tabs.new"), ("ctrl+cmd+f9", "palette.show")]).sequences.count, 1)
        // A menu's own key no command holds.
        let menu = NSMenu()
        menu.addItem(withTitle: "Odd One", action: nil, keyEquivalent: "j")
        let quit = keys([("cmd+j t", "tabs.new")])
        XCTAssertEqual(quit.sequences.count, 1)
        quit.apply(to: menu)
        XCTAssertEqual(quit.sequences, [])
        XCTAssertTrue(quit.sequenceProblems[0].contains("Odd One"))
    }

    func testWhatCantTakeTwoKeysIsSaid() {
        let odd = keys([("j t", "tabs.new"), ("cmd+j escape", "tabs.new"), ("cmd+j d", "editor.foldAll")])
        XCTAssertEqual(odd.sequences, [])
        XCTAssertEqual(odd.sequenceProblems.count, 3)
        let twice = keys([("cmd+j t", "tabs.new"), ("cmd+j t", "splits.bestFit")])
        XCTAssertEqual(twice.sequences.map(\.command), ["splits.bestFit"])
        XCTAssertEqual(twice.sequenceProblems.count, 1)
        XCTAssertEqual(keys([("cmd+j t x", "tabs.new")]).problems.count, 1)
    }

    func testPressing() throws {
        let bindings = [
            KeySequenceBinding(sequence: try XCTUnwrap(KeySequence("cmd+j t")), command: "tabs.new"),
            KeySequenceBinding(sequence: try XCTUnwrap(KeySequence("cmd+j cmd+t")), command: "splits.bestFit"),
        ]
        let model = KeySequenceModel()
        func press(_ text: String, isRepeat: Bool = false) -> KeySequenceModel.Outcome {
            model.press(KeyCombo(text), isRepeat: isRepeat, sequences: { bindings })
        }
        XCTAssertEqual(press("cmd+t"), .pass)
        XCTAssertEqual(press("cmd+j"), .taken)
        XCTAssertEqual(model.pending?.next.count, 2)
        XCTAssertEqual(press("cmd+j", isRepeat: true), .taken)
        XCTAssertNotNil(model.pending)
        XCTAssertEqual(press("t"), .run("tabs.new"))
        XCTAssertNil(model.pending)
        XCTAssertEqual(press("t"), .pass)
        _ = press("cmd+j")
        XCTAssertEqual(press("cmd+t"), .run("splits.bestFit"))
        _ = press("cmd+j")
        XCTAssertEqual(press("escape"), .taken)
        XCTAssertNil(model.pending)
        _ = press("cmd+j")
        XCTAssertEqual(press("x"), .unknown)
        XCTAssertNil(model.pending)
        model.timeout = 0.05
        _ = press("cmd+j")
        let gone = expectation(description: "timed out")
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { gone.fulfill() }
        wait(for: [gone], timeout: 3)
        XCTAssertNil(model.pending)
        XCTAssertEqual(press("t"), .pass)
    }
}
