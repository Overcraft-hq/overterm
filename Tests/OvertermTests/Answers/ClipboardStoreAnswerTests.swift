import XCTest

@testable import Overterm

/// The clipboard history's SQLite file, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): a run of `ClipboardStore` calls on a file of the
/// test's own and what each answered, then the file's and its folder's
/// modes. Every copy here is made up.
final class ClipboardStoreAnswerTests: XCTestCase {
    nonisolated(unsafe) static let runs: [[[Any]]] = [
        [["count", false], ["last"], ["recent", 10, ""]],
        [
            ["text", "hello", "text", "com.example.editor", "Editor", false, 1000], ["text", "https://example.com", "link", "com.example.web", "Web", false, 1001],
            ["image", "iVBORw0KGgo=", "Image 2×2", "com.example.paint", "Paint", false, 1002], ["last"], ["count", false], ["recent", 10, ""],
            ["image?", 3], ["image?", 1], ["image?", 99],
        ],
        [
            ["text", "one", "text", "", "", false, 10], ["text", "two", "text", "", "", true, 20], ["text", "three", "text", "", "", false, 30],
            ["pin", 1, true], ["recent", 10, ""], ["recent", 2, ""], ["count", true], ["deleteSecrets"], ["count", true], ["recent", 10, ""],
            ["pin", 1, false], ["recent", 10, ""],
        ],
        [
            ["text", "100% done", "text", "", "Notes", false, 1], ["text", "a_b", "text", "", "", false, 2], ["text", "back\\slash", "text", "", "", false, 3],
            ["text", "secret sauce", "text", "", "", true, 4], ["text", "plain", "text", "", "Café App", false, 5], ["recent", 10, "%"], ["recent", 10, "_"],
            ["recent", 10, "\\"], ["recent", 10, "sauce"], ["recent", 10, "  plain  "], ["recent", 10, "café"], ["recent", 10, "CAFÉ"], ["recent", 10, "PLAIN"],
            ["recent", 10, "notes"],
        ],
        [
            ["text", "a", "text", "", "", false, 100], ["text", "b", "text", "", "", false, 200], ["text", "c", "text", "", "", false, 300],
            ["text", "d", "text", "", "", false, 400], ["pin", 1, true], ["limits", 2, 0, 0], ["recent", 10, ""], ["limits", 0, 1, 86_600], ["recent", 10, ""],
            ["limits", 1, 0, 0], ["recent", 10, ""], ["clear"], ["recent", 10, ""], ["deleteAll"], ["count", false],
        ],
        [
            ["text", "nul\u{0}inside", "text", "", "", false, 1], ["text", "#ff0000", "color", "a", "b", false, 2], ["text", "/repo/acme/a.txt", "file", "", "", false, 3],
            ["text", "", "unknown-kind", "", "", false, 4], ["last"], ["delete", 2], ["delete", 42], ["recent", 10, ""], ["recent", 0, ""],
            ["image", "", "empty", "", "", true, 5], ["last"], ["image?", 5],
        ],
    ]

    static func item(_ item: ClipItem) -> [String: Any] {
        [
            "id": item.id, "kind": item.kind.rawValue, "text": item.text, "app": item.app, "appName": item.appName, "pinned": item.pinned, "secret": item.secret,
            "createdAt": item.createdAt.timeIntervalSince1970,
        ]
    }

    func testRuns() throws {
        let manager = FileManager.default
        var cases: [SharedAnswers.Case] = []
        for run in Self.runs {
            let base = manager.temporaryDirectory.appendingPathComponent("overterm-clipboard-store-\(UUID().uuidString)")
            defer { try? manager.removeItem(at: base) }
            let file = base.appendingPathComponent("history/clipboard.sqlite")
            let store = ClipboardStore(url: file)
            var answers: [Any] = []
            for op in run {
                let name = op[0] as! String
                switch name {
                case "text":
                    answers.append(
                        store.insertText(
                            op[1] as! String, kind: ClipKind(rawValue: op[2] as! String) ?? .text, app: op[3] as! String, appName: op[4] as! String,
                            secret: op[5] as! Bool, at: Date(timeIntervalSince1970: TimeInterval(op[6] as! Int))))
                case "image":
                    answers.append(
                        store.insertImage(
                            Data(base64Encoded: op[1] as! String)!, summary: op[2] as! String, app: op[3] as! String, appName: op[4] as! String,
                            secret: op[5] as! Bool, at: Date(timeIntervalSince1970: TimeInterval(op[6] as! Int))))
                case "pin":
                    store.setPinned(Int64(op[1] as! Int), op[2] as! Bool)
                    answers.append(NSNull())
                case "delete":
                    store.delete(Int64(op[1] as! Int))
                    answers.append(NSNull())
                case "clear":
                    store.clearUnpinned()
                    answers.append(NSNull())
                case "deleteSecrets": answers.append(store.deleteSecrets())
                case "deleteAll":
                    store.deleteAll()
                    answers.append(NSNull())
                case "limits":
                    store.enforceLimits(maxItems: op[1] as! Int, retentionDays: op[2] as! Int, now: Date(timeIntervalSince1970: TimeInterval(op[3] as! Int)))
                    answers.append(NSNull())
                case "recent": answers.append(store.recent(limit: op[1] as! Int, query: op[2] as! String).map(Self.item))
                case "image?": answers.append(store.imageData(Int64(op[1] as! Int))?.base64EncodedString() as Any? ?? NSNull())
                case "count": answers.append(store.count(secretOnly: op[1] as! Bool))
                case "last": answers.append(store.lastText() as Any? ?? NSNull())
                default: XCTFail("no op \(name)")
                }
            }
            let mode = try manager.attributesOfItem(atPath: file.path)[.posixPermissions] as? Int
            let folderMode = try manager.attributesOfItem(atPath: file.deletingLastPathComponent().path)[.posixPermissions] as? Int
            cases.append(.init(run, ["answers": answers, "open": store.isOpen, "mode": mode as Any? ?? NSNull(), "folderMode": folderMode as Any? ?? NSNull()]))
        }
        SharedAnswers.check("clipboard", "store", cases)
    }
}
