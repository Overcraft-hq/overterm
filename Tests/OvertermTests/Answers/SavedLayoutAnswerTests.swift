import XCTest

@testable import Overterm
@testable import OvertermCore

/// Saved layouts, for the Rust side (`SharedAnswers`, docs/rust-answers.md):
/// `layouts.json` read and written again by `SavedLayouts` itself — the
/// file's bytes as Swift writes them, or that it can't be read — and a
/// pane's folder kept and found again, what it types, the menu's line.
/// Every path here is made up.
final class SavedLayoutAnswerTests: XCTestCase {
    static let files: [String] = [
        "",
        "not json",
        "[]",
        "{}",
        #"[{"name":"dev","tabs":[]}]"#,
        #"[{"name":"dev","color":"green","tabs":[{"title":"work","focusedPane":1,"panes":{"split":{"axis":"vertical","ratio":0.3,"first":{"pane":{"_0":{"folder":"web","command":"npm run dev"}}},"second":{"pane":{"_0":{"folder":"api","agent":"claude","isolation":"sandbox"}}}}}},{"panes":{"pane":{"_0":{"folder":"","command":"kubectl get pods","kubeContext":"prod","kubeNamespace":"shop"}}}}]}]"#,
        #"[{"name":"zeta","tabs":[]},{"name":"Alpha","tabs":[]},{"name":"layout 10","tabs":[]},{"name":"layout 9","tabs":[]},{"name":"beta","tabs":[]}]"#,
        #"[{"name":"a/b \"quoted\"","tabs":[{"panes":{"pane":{"_0":{"folder":"/var/log/x","command":"tail -f a\nb\tc"}}}}]}]"#,
        #"[{"name":"unknown agent","tabs":[{"panes":{"pane":{"_0":{"folder":"","agent":"cursor"}}}}]}]"#,
        #"[{"name":"no folder","tabs":[{"panes":{"pane":{"_0":{"command":"ls"}}}}]}]"#,
        #"[{"name":"two keys","tabs":[{"panes":{"pane":{"_0":{"folder":""}},"split":{}}}]}]"#,
        #"[{"name":"null color","color":null,"tabs":[{"title":null,"panes":{"pane":{"_0":{"folder":"","agent":null}}}}]}]"#,
        #"[{"name":"extra","unknown":1,"tabs":[{"panes":{"pane":{"_0":{"folder":"x","more":true}}}}]}]"#,
        #"[{"name":"whole ratio","tabs":[{"panes":{"split":{"axis":"diagonal","ratio":1,"first":{"pane":{"_0":{"folder":""}}},"second":{"pane":{"_0":{"folder":""}}}}}}]}]"#,
        #"[{"name":"ratio text","tabs":[{"panes":{"split":{"axis":"horizontal","ratio":"0.5","first":{"pane":{"_0":{"folder":""}}},"second":{"pane":{"_0":{"folder":""}}}}}}]}]"#,
        #"[{"name":"focus","tabs":[{"focusedPane":2.0,"panes":{"pane":{"_0":{"folder":""}}}}]}]"#,
        #"[{"name":"focus half","tabs":[{"focusedPane":1.5,"panes":{"pane":{"_0":{"folder":""}}}}]}]"#,
        #"[{"name":"isolated shell","tabs":[{"panes":{"pane":{"_0":{"folder":"","command":"  ","isolation":"container"}}}}]}]"#,
        #"[{"name":"bad isolation","tabs":[{"panes":{"pane":{"_0":{"folder":"","agent":"codex","isolation":"vm"}}}}]}]"#,
        #"[{"name":"ratio","tabs":[{"panes":{"split":{"axis":"vertical","ratio":0.6180339887498949,"first":{"pane":{"_0":{"folder":""}}},"second":{"split":{"axis":"horizontal","ratio":0.25,"first":{"pane":{"_0":{"folder":"a"}}},"second":{"pane":{"_0":{"folder":"b","agent":"gemini"}}}}}}}}]}]"#,
        #"[{"name":"dup","tabs":[]},{"name":"dup","color":"red","tabs":[]}]"#,
        #"[{"name":"é","tabs":[]},{"name":"e","tabs":[]},{"name":"ż","tabs":[]}]"#,
        #"[{"tabs":[]}]"#,
        #"[{"name":"no tabs"}]"#,
        #"[{"name":"pane not object","tabs":[{"panes":"pane"}]}]"#,
        "[1]",
    ]

    func testTheFile() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-layout-answers-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var cases: [SharedAnswers.Case] = []
        for text in Self.files {
            let file = folder.appendingPathComponent("layouts.json")
            try? FileManager.default.removeItem(at: file)
            try Data(text.utf8).write(to: file)
            let readable = (try? JSONDecoder().decode([SavedLayout].self, from: Data(text.utf8))) != nil
            guard readable else {
                cases.append(.init(text, ["unreadable": true]))
                continue
            }
            let layouts = SavedLayouts.load(from: file)
            // Written again through the app's own writer: nothing removed.
            try SavedLayouts.remove(named: "\u{1}none", from: file)
            let written = try String(contentsOf: file, encoding: .utf8)
            cases.append(
                .init(
                    text,
                    [
                        "written": written, "summaries": layouts.map(\.summary),
                        "leaves": layouts.map { $0.tabs.map { $0.panes.leaves.map(\.folder) } },
                    ] as [String: Any]))
        }
        SharedAnswers.check("layouts", "file", cases)
    }

    func testFolders() {
        let kept: [(String?, String)] = [
            ("/w/shop/web", "/w/shop"), ("/w/shop/web/src/", "/w/shop/"), ("/w/shop", "/w/shop"), (nil, "/w/shop"), ("", "/w/shop"),
            ("/w/shop-two/web", "/w/shop"), ("/var/log", "/w/shop"), ("/w//shop/./web", "/w/shop"), ("/w/shop/web/../api", "/w/shop"),
            ("/w/shop/", "/w/shop"), ("relative/x", "/w/shop"), ("/", "/"), ("/a", "/"), ("/w/shop/a b/c", "/w/shop"),
        ]
        SharedAnswers.check(
            "layouts", "folder",
            kept.map { .init(["path": $0.0 as Any? ?? NSNull(), "checkout": $0.1], SavedLayout.folder($0.0, relativeTo: $0.1)) })
        let present = ["/w/two", "/w/two/web", "/var/log", "/w/two/a b", "/w/two/web/src"]
        let found: [(String, String)] = [
            ("web", "/w/two"), ("api", "/w/two"), ("", "/w/two"), ("/var/log", "/w/two"), ("../../etc", "/w/two"), ("web/../web", "/w/two"),
            ("a b", "/w/two"), ("web/src", "/w/two/"), ("web//src", "/w/two"), ("web/src/", "/w/two"), ("/var//log/", "/w/two"),
            ("/var/nothing", "/w/two"), ("..", "/w/two"), ("x..y", "/w/two"),
        ]
        SharedAnswers.check(
            "layouts", "resolve",
            found.map {
                .init(["folder": $0.0, "checkout": $0.1, "present": present], SavedLayout.resolve($0.0, in: $0.1, exists: { present.contains($0) }))
            })
    }

    func testWhatAPaneTypesAndTheNames() {
        let inputs: [(String?, String?, Bool)] = [
            ("claude", "npm run dev", false), (nil, "npm run dev", false), (nil, "kubectl get pods", true), (nil, "a\nrm -rf x", true),
            (nil, "  ", false), (nil, nil, false), (nil, " ls \n", false), ("codex --yolo", nil, true), (nil, "a\r\nb", false),
        ]
        SharedAnswers.check(
            "layouts", "start-input",
            inputs.map {
                .init(
                    ["agentCommand": $0.0 as Any? ?? NSNull(), "command": $0.1 as Any? ?? NSNull(), "holdReturn": $0.2],
                    SavedLayout.startInput(agentCommand: $0.0, command: $0.1, holdReturn: $0.2) as Any? ?? NSNull())
            })
        let names = ["", "  ", " dev ", "dev", "\n\tx\n"]
        SharedAnswers.check("layouts", "clean-name", names.map { .init($0, SavedLayout.cleanName($0) as Any? ?? NSNull()) })
        let leaves: [(String?, String?, String?)] = [(nil, nil, nil), ("claude", "   ", "sandbox"), (nil, "npm run dev", "sandbox"), ("pi", " x ", nil)]
        SharedAnswers.check(
            "layouts", "leaf",
            leaves.map { input in
                let leaf = SavedLayout.Leaf(
                    folder: "web", agent: input.0.flatMap(Agent.init(rawValue:)), command: input.1, isolation: input.2.flatMap(AgentIsolation.init(rawValue:)))
                return .init(
                    ["agent": input.0 as Any? ?? NSNull(), "command": input.1 as Any? ?? NSNull(), "isolation": input.2 as Any? ?? NSNull()],
                    ["command": leaf.command as Any? ?? NSNull(), "isolation": leaf.isolation?.rawValue as Any? ?? NSNull()])
            })
    }
}
