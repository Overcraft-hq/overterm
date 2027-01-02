import XCTest

@testable import OvertermCore

/// Vim's keys, for the Rust side (`SharedAnswers`, docs/rust-answers.md):
/// a text with `|` at the cursor, the keys pressed as the engine's tests
/// write them (`<esc>`, `<cr>`, `<c-r>`), and what the text, the cursor and
/// the clipboard are after them. The inputs are `Fixtures/vim-keys.json`:
/// `engine` every case of `VimEngineTests`, `vim` the cases Vim itself was
/// asked by the Rust engine's tests. Where Rust follows Vim and this engine
/// doesn't, `Tests/Answers/vim/*.differs.jsonl` says so.
@MainActor
final class VimAnswerTests: XCTestCase {
    /// A text view as the engine's own tests have it: a string, a selection,
    /// undo by whole snapshots of the outermost group, the caret at the change.
    final class Pane: VimBuffer {
        let storage: NSMutableString
        var selection = NSRange(location: 0, length: 0)
        var clipboard: String?
        private var undoStack: [String] = []
        private var redoStack: [String] = []
        private var depth = 0
        private var snapshot: String?

        init(_ text: String) { storage = NSMutableString(string: text) }

        var text: NSString { storage }
        var visibleCharacterRange: NSRange { NSRange(location: 0, length: storage.length) }
        func scroll(_ request: VimScroll) {}
        func fold(_ request: VimFold) {}
        func indentUnit() -> String { "    " }

        func replace(_ range: NSRange, with string: String) {
            beginUndoGroup()
            storage.replaceCharacters(in: range, with: string)
            selection = NSRange(location: range.location + string.utf16.count, length: 0)
            endUndoGroup()
        }

        func beginUndoGroup() {
            if depth == 0 { snapshot = storage as String }
            depth += 1
        }

        func endUndoGroup() {
            depth -= 1
            if depth == 0, let snapshot, snapshot != storage as String {
                undoStack.append(snapshot)
                redoStack = []
            }
        }

        func undo() { swapIn(from: &undoStack, to: &redoStack) }
        func redo() { swapIn(from: &redoStack, to: &undoStack) }

        private func swapIn(from: inout [String], to: inout [String]) {
            guard let restored = from.popLast() else { return }
            let current = storage as String
            to.append(current)
            let a = Array(current.utf16)
            let b = Array(restored.utf16)
            var i = 0
            while i < a.count && i < b.count && a[i] == b[i] { i += 1 }
            storage.setString(restored)
            selection = NSRange(location: min(i, b.count), length: 0)
        }

        /// What the text view does with a key the engine left to it.
        func type(_ key: VimKey) {
            switch key.named {
            case .backspace:
                let p = selection.location
                guard p > 0 else { return }
                let r = storage.rangeOfComposedCharacterSequence(at: p - 1)
                replace(NSRange(location: r.location, length: p - r.location), with: "")
            case .enter: replace(selection, with: "\n")
            case .tab: replace(selection, with: "\t")
            case .left: selection = NSRange(location: max(0, selection.location - 1), length: 0)
            case .right: selection = NSRange(location: min(storage.length, selection.location + 1), length: 0)
            case .some: break
            case nil: replace(selection, with: key.characters)
            }
        }
    }

    /// `ciwfoo<esc>` as keys, as `VimEngineTests.keys` reads them.
    static func keys(_ s: String) -> [VimKey] {
        var out: [VimKey] = []
        var chars = Array(s)
        while !chars.isEmpty {
            if chars[0] == "<", let end = chars.firstIndex(of: ">"), end > 1 {
                let name = String(chars[1..<end]).lowercased()
                let named: [String: VimKey.Named] = [
                    "esc": .escape, "cr": .enter, "bs": .backspace, "tab": .tab, "del": .delete,
                    "left": .left, "right": .right, "up": .up, "down": .down,
                ]
                if let n = named[name] {
                    out.append(VimKey(n))
                    chars.removeFirst(end + 1)
                    continue
                }
                if name.hasPrefix("c-"), name.count == 3 {
                    out.append(VimKey(String(name.last!), modifiers: .control))
                    chars.removeFirst(end + 1)
                    continue
                }
            }
            out.append(VimKey(String(chars.removeFirst())))
        }
        return out
    }

    /// The text and the clipboard after the keys, `|` at the cursor.
    static func answer(text marked: String, keys: String, clipboard: String?) -> [String: Any] {
        // The first `|` alone: a text may have others.
        let cursor = (marked as NSString).range(of: "|")
        let text = cursor.location == NSNotFound ? marked : (marked as NSString).replacingCharacters(in: cursor, with: "")
        let pane = Pane(text)
        pane.selection = NSRange(location: cursor.location == NSNotFound ? 0 : cursor.location, length: 0)
        pane.clipboard = clipboard
        let engine = VimEngine(buffer: pane)
        engine.reset()
        for key in Self.keys(keys) where !engine.handle(key) {
            pane.type(key)
        }
        let shown = NSMutableString(string: pane.storage)
        shown.insert("|", at: min(engine.cursor, shown.length))
        return ["after": shown as String, "copied": pane.clipboard ?? NSNull()]
    }

    static let fixture = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("Fixtures/vim-keys.json")

    func testKeys() throws {
        let data = try Data(contentsOf: Self.fixture)
        let files = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: [[String: Any]]])
        for name in ["engine", "vim"] {
            let cases = try XCTUnwrap(files[name]).map { item -> SharedAnswers.Case in
                let text = item["text"] as? String ?? ""
                let keys = item["keys"] as? String ?? ""
                let clipboard = item["clipboard"] as? String
                let input: [String: Any] = ["text": text, "keys": keys, "clipboard": clipboard ?? NSNull()]
                return SharedAnswers.Case(input, Self.answer(text: text, keys: keys, clipboard: clipboard))
            }
            XCTAssertGreaterThan(cases.count, 200)
            SharedAnswers.check("vim", name, cases)
        }
    }
}
