import XCTest

@testable import Overterm
@testable import OvertermShell

/// `session.json`, for the Rust side (`SharedAnswers`, docs/rust-answers.md):
/// a file read by `SessionState` — whether it can be, each window's tabs,
/// panes and islands as a launch reads them, what comes back, the saved
/// texts it names — and the file Swift writes of it again, which the Rust
/// side reads too. Every path here is made up; none of the inputs has a key
/// of what Rust doesn't keep (the browser's pages, Kubernetes pins, the
/// editor, scheduled prompts).
final class SessionAnswerTests: XCTestCase {
    static let files: [String] = [
        "",
        "not json",
        "{}",
        #"{"tabs":[]}"#,
        #"{"tabs":[{"isPinned":false}]}"#,
        #"{"tabs":[{}]}"#,
        #"{"tabs":[{"isPinned":false,"workingDirectory":"/work/shop","customTitle":"api","color":"green","scrollback":"a.txt","isMuted":true}],"selectedIndex":0}"#,
        #"{"tabs":[{"isPinned":true,"workingDirectory":"/work"},{"isPinned":false,"color":"teal"}],"selectedIndex":1}"#,
        #"{"tabs":[{"isPinned":false,"workingDirectory":"/w","panes":{"split":{"axis":"horizontal","ratio":0.3,"first":{"pane":{"directory":"/w/a","scrollback":"1.txt"}},"second":{"split":{"axis":"vertical","ratio":0.5,"first":{"pane":{"directory":"/w/b"}},"second":{"pane":{}}}}}},"focusedPane":2,"zoomedPane":1,"paneNames":["web",null,"db"]}]}"#,
        #"{"tabs":[{"isPinned":false,"panes":{"split":{"axis":"diagonal","ratio":1.5,"first":{"pane":{"directory":"/a"}},"second":{"pane":{"directory":"/b"}}}}}]}"#,
        #"{"tabs":[{"isPinned":false,"panes":{"split":{"axis":"vertical","ratio":-1,"first":{"pane":{"directory":"/a"}},"second":{"pane":{"directory":"/b"}}}}}]}"#,
        #"{"tabs":[{"isPinned":false,"group":0},{"isPinned":false,"group":1},{"isPinned":false}],"groups":[{"name":"shop","color":"blue","isCollapsed":true,"isStashed":false,"boundFolder":"/work/shop","restoresOnLaunch":true,"takesNewTabs":false},{"name":"old","color":"red","isCollapsed":false,"isStashed":true,"restoresOnLaunch":false}]}"#,
        #"{"tabs":[{"isPinned":false,"group":0}],"groups":[{"name":"gone","color":"red","isCollapsed":false,"isStashed":false,"restoresOnLaunch":false}]}"#,
        #"{"tabs":[{"isPinned":false,"group":5}],"groups":[]}"#,
        #"{"tabs":[{"isPinned":false,"group":0}],"groups":[{"name":"g","color":"blue","isCollapsed":false,"isStashed":false,"folder":"/old/binding","restoresOnLaunch":true}]}"#,
        #"{"tabs":[{"isPinned":false}],"groups":[{"name":"g","color":"blue"}]}"#,
        #"{"tabs":[{"isPinned":false,"agent":"claude","workingDirectory":"/w"}]}"#,
        #"{"tabs":[{"isPinned":false,"agent":"claude","paneAgents":[null]}]}"#,
        #"{"tabs":[{"isPinned":false,"panes":{"split":{"axis":"horizontal","ratio":0.5,"first":{"pane":{"directory":"/a"}},"second":{"pane":{"directory":"/b"}}}},"paneAgents":[{"agent":"codex"},{"agent":"claude","session":"0b5e","isolation":"sandbox"}]}]}"#,
        #"{"tabs":[{"isPinned":false,"paneAgents":[{"agent":"cursor"}]}]}"#,
        #"{"tabs":[{"isPinned":false,"scrollback":"t1.txt"}],"scrollbackSavedAt":788918400.5}"#,
        #"{"tabs":[{"isPinned":false,"scrollback":"a.txt"}],"otherWindows":[{"tabs":[{"isPinned":false,"scrollback":"b.txt"},{"isPinned":false,"panes":{"split":{"axis":"horizontal","ratio":0.5,"first":{"pane":{"scrollback":"c.txt"}},"second":{"pane":{"scrollback":"a.txt"}}}}}],"selectedIndex":1,"otherWindows":[{"tabs":[{"isPinned":false,"scrollback":"nested.txt"}]}]}]}"#,
        #"{"tabs":[],"otherWindows":[]}"#,
        #"{"tabs":[{"isPinned":false,"workingDirectory":"/w","file":"/w/a.rs","place":{"from":[1,1],"to":[1,1],"top":1},"panePrompts":[null],"unknown":{"x":1}}],"window":{"x":10},"extra":true}"#,
        #"{"tabs":[{"isPinned":"no"}]}"#,
        #"{"tabs":{}}"#,
        #"{"tabs":[{"isPinned":false,"selectedIndex":0}],"selectedIndex":-1}"#,
        #"{"tabs":[{"isPinned":false,"workingDirectory":"/w/é","customTitle":"a \"b\"\nc"}]}"#,
    ]

    func testTheFile() {
        let cases = Self.files.map { text -> SharedAnswers.Case in
            guard let state = try? JSONDecoder().decode(SessionState.self, from: Data(text.utf8)) else {
                return .init(text, ["unreadable": true])
            }
            let written = (try? state.encoded()).map { String(decoding: $0, as: UTF8.self) } ?? ""
            return .init(text, ["read": Self.summary(state), "written": written])
        }
        SharedAnswers.check("window", "session", cases)
    }

    static func summary(_ state: SessionState) -> [String: Any] {
        [
            "windows": state.windows.map { window in
                [
                    "tabs": window.tabs.map(tab),
                    "selectedIndex": window.selectedIndex.map { $0 as Any } ?? NSNull(),
                    "groups": (window.groups ?? []).map(group),
                    "restoresAnyTab": window.restoresAnyTab,
                    "scrollbackSavedAt": window.scrollbackSavedAt.map { $0.timeIntervalSinceReferenceDate as Any } ?? NSNull(),
                ] as [String: Any]
            },
            "scrollbackFiles": state.scrollbackFiles.sorted(),
        ]
    }

    static func tab(_ tab: SessionState.TabState) -> [String: Any] {
        func some(_ value: Any?) -> Any { value ?? NSNull() }
        let leaves: [[Any]]
        let tree: String
        if let panes = tab.panes {
            var made: [[Any]] = []
            let built = panes.tree { directory, scrollback -> Leaf in
                made.append([some(directory), some(scrollback)])
                return Leaf(made.count - 1)
            }
            leaves = made
            tree = text(built)
        } else {
            leaves = [[some(tab.workingDirectory), some(tab.scrollback)]]
            tree = "0"
        }
        let resumes = leaves.indices.map { index in
            tab.resume(ofPane: index).map { [$0.agent.rawValue, some($0.session), some($0.isolation?.rawValue)] as Any } ?? NSNull()
        }
        return [
            "workingDirectory": some(tab.workingDirectory), "customTitle": some(tab.customTitle), "color": some(tab.color),
            "isPinned": tab.isPinned, "isMuted": some(tab.isMuted), "group": some(tab.group),
            "focusedPane": some(tab.focusedPane), "zoomedPane": some(tab.zoomedPane),
            "names": leaves.indices.map { some(tab.name(ofPane: $0)) },
            "panes": tree, "leaves": leaves, "resumes": resumes,
        ]
    }

    static func group(_ group: SessionState.GroupState) -> [Any] {
        [
            group.name, group.color, group.isCollapsed, group.isStashed, group.boundFolder.map { $0 as Any } ?? NSNull(), group.restoresOnLaunch,
            group.takesNewTabs.map { $0 as Any } ?? NSNull(),
        ]
    }

    /// A pane, by its place as the panes are read.
    final class Leaf {
        let place: Int
        init(_ place: Int) { self.place = place }
    }

    static func text(_ tree: SplitTree<Leaf>) -> String {
        switch tree {
        case .leaf(let leaf): "\(leaf.place)"
        case .split(let axis, let ratio, let first, let second):
            "(\(axis == .horizontal ? "h" : "v") \((ratio * 10_000).rounded() / 10_000) \(text(first)) \(text(second)))"
        }
    }
}
