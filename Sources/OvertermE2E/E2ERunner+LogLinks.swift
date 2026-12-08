#if E2E
import AppKit

/// FLOW-G9 in the real window: a log line's `file:line` — a container's
/// path, not this Mac's — found in the checkout and opened in the editor
/// at its line; one that isn't there said, nothing opened.
extension E2ERunner {
    func logLinkChecks() async {
        let checkout = FileManager.default.temporaryDirectory.appendingPathComponent("ot-loglinks-\(getpid())")
        defer { try? FileManager.default.removeItem(at: checkout) }
        let file = checkout.appendingPathComponent("src/orders/handler.ts")
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? Data("const a = 1\nconst b = 2\nthrow new Error('no')\n".utf8).write(to: file)
        let place = LogLinkPlace(checkout: checkout.path)
        let line = "Error: no\n    at handler (/app/src/orders/handler.ts:3:7)"
        check("the stack's frame is a link", LogFileLinks.tokens(in: line) == ["/app/src/orders/handler.ts:3"], "\(LogFileLinks.tokens(in: line))")
        LogsPane.open("/app/src/orders/handler.ts:3", place: place)
        check(
            "a container's path opens in the checkout, at its line",
            await eventually(8) { self.app.editor?.document.url?.lastPathComponent == "handler.ts" && self.app.editor?.selectedLine == 3 },
            "\(app.editor?.document.url?.path ?? "none"):\(app.editor?.selectedLine ?? 0)")
        let said = LogsPane.notFound
        var missing: [String] = []
        LogsPane.notFound = { token, _ in missing.append(token) }
        LogsPane.open("/app/src/missing.ts:1", place: place)
        check("one that isn't there is said", await eventually(5) { missing == ["/app/src/missing.ts:1"] }, "\(missing)")
        LogsPane.notFound = said
    }
}
#endif
