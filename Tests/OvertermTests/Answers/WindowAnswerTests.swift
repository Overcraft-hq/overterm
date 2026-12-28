import XCTest

@testable import Overterm
@testable import OvertermCore

/// The window's rules, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): a tab's panes (`SplitTree`), which island a new
/// tab joins (`NewTabGroup`), and the strip's order, pins, islands and
/// selection (`TabStore`, `TabStore+Groups`), each a script of steps and
/// what the store holds after every one. Rust: `overterm-layout`.
@MainActor
final class WindowAnswerTests: XCTestCase {
    // MARK: Splits

    /// A pane, by its number.
    final class Pane {
        let number: Int
        init(_ number: Int) { self.number = number }
    }

    static func ratio(_ value: Double) -> Double { (value * 10_000).rounded() / 10_000 }

    static func text(_ tree: SplitTree<Pane>) -> String {
        switch tree {
        case .leaf(let pane): "\(pane.number)"
        case .split(let axis, let ratio, let first, let second):
            "(\(axis == .horizontal ? "h" : "v") \(Self.ratio(ratio)) \(text(first)) \(text(second)))"
        }
    }

    static func direction(_ word: String) -> SplitTree<Pane>.Direction {
        switch word {
        case "left": .left
        case "up": .up
        case "down": .down
        default: .right
        }
    }

    static let focuses: [(String, SplitTree<Pane>.Focus)] = [
        ("previous", .previous), ("next", .next), ("left", .left), ("right", .right), ("up", .up), ("down", .down),
    ]

    /// Each script begins with pane 1 alone. A step: `["insert", new, at,
    /// direction]`, `["remove", pane]`, `["equalize"]`, `["ratio", value,
    /// path]`, `["resize", pane, direction, amount]`, `["swap", a, b]`,
    /// `["rotate", pane]`.
    static let splitScripts: [[[Any]]] = [
        [["insert", 2, 1, "right"]],
        [["insert", 2, 1, "left"]],
        [["insert", 2, 1, "down"]],
        [["insert", 2, 1, "up"]],
        [["insert", 2, 1, "right"], ["insert", 3, 2, "down"], ["insert", 4, 1, "down"]],
        [["insert", 2, 1, "right"], ["insert", 3, 2, "right"], ["insert", 4, 3, "right"], ["equalize"]],
        [["insert", 2, 1, "right"], ["insert", 3, 2, "down"], ["insert", 4, 3, "right"], ["equalize"]],
        [["insert", 2, 1, "right"], ["insert", 3, 2, "down"], ["remove", 2]],
        [["insert", 2, 1, "right"], ["insert", 3, 2, "down"], ["remove", 1]],
        [["insert", 2, 1, "right"], ["remove", 2], ["remove", 1]],
        [["insert", 2, 1, "right"], ["remove", 9]],
        [["insert", 2, 9, "right"]],
        [["insert", 2, 1, "right"], ["ratio", 0.3, []]],
        [["insert", 2, 1, "right"], ["ratio", 0.01, []]],
        [["insert", 2, 1, "right"], ["ratio", 0.99, []]],
        [["insert", 2, 1, "right"], ["insert", 3, 2, "down"], ["ratio", 0.25, [true]], ["ratio", 0.7, [false]]],
        [["insert", 2, 1, "right"], ["ratio", 0.4, [true]]],
        [["insert", 2, 1, "right"], ["resize", 1, "right", 0.1]],
        [["insert", 2, 1, "right"], ["resize", 2, "left", 0.2]],
        [["insert", 2, 1, "right"], ["resize", 1, "down", 0.1]],
        [["insert", 2, 1, "right"], ["resize", 1, "right", 0.6]],
        [["insert", 2, 1, "right"], ["insert", 3, 2, "down"], ["resize", 3, "up", 0.1], ["resize", 3, "left", 0.1]],
        [["insert", 2, 1, "right"], ["insert", 3, 2, "down"], ["swap", 1, 3]],
        [["insert", 2, 1, "right"], ["swap", 1, 1]],
        [["insert", 2, 1, "right"], ["insert", 3, 2, "down"], ["rotate", 3]],
        [["insert", 2, 1, "right"], ["insert", 3, 2, "down"], ["rotate", 1]],
        [["rotate", 1]],
        [["insert", 2, 1, "right"], ["insert", 3, 1, "down"], ["insert", 4, 2, "down"], ["insert", 5, 4, "right"], ["equalize"]],
    ]

    /// After every step: the tree and its panes in reading order; after the
    /// last: each pane's rectangle in 1000 by 600 (1 point dividers), and
    /// where each move goes from each pane.
    func testSplits() {
        var cases: [SharedAnswers.Case] = []
        for script in Self.splitScripts {
            var panes: [Int: Pane] = [1: Pane(1)]
            func pane(_ value: Any) -> Pane {
                let number = value as! Int
                if let known = panes[number] { return known }
                let made = Pane(number)
                panes[number] = made
                return made
            }
            var tree: SplitTree<Pane>? = .leaf(panes[1]!)
            var steps: [Any] = []
            for step in script {
                guard let current = tree else { break }
                let verb = step[0] as! String
                switch verb {
                case "insert": tree = current.inserting(pane(step[1]), at: pane(step[2]), Self.direction(step[3] as! String))
                case "remove": tree = current.removing(pane(step[1]))
                case "equalize": tree = current.equalized()
                case "ratio": tree = current.settingRatio(step[1] as! Double, at: step[2] as! [Bool])
                case "resize": tree = current.resizing(pane(step[1]), toward: Self.direction(step[2] as! String), by: step[3] as! Double)
                case "swap": tree = current.swapping(pane(step[1]), with: pane(step[2]))
                case "rotate": tree = current.rotating(at: pane(step[1]))
                default: XCTFail("no step \(verb)")
                }
                steps.append(tree.map { ["tree": Self.text($0), "leaves": $0.leaves.map(\.number)] as Any } ?? NSNull())
            }
            var answer: [String: Any] = ["steps": steps]
            if let tree {
                let laid = tree.layout(in: CGRect(x: 0, y: 0, width: 1000, height: 600))
                answer["panes"] = laid.panes.map { pane, rect in
                    [pane.number, Double(rect.minX), Double(rect.minY), Double(rect.width), Double(rect.height)]
                }
                answer["dividers"] = laid.dividers.map { divider in
                    [
                        divider.path, divider.axis == .horizontal ? "h" : "v", Double(divider.rect.minX), Double(divider.rect.minY),
                        Double(divider.rect.width), Double(divider.rect.height),
                    ] as [Any]
                }
                var moves: [String: Any] = [:]
                for leaf in tree.leaves {
                    var from: [String: Any] = [:]
                    for (name, focus) in Self.focuses {
                        from[name] = tree.neighbor(of: leaf, focus).map { $0.number as Any } ?? NSNull()
                    }
                    moves["\(leaf.number)"] = from
                }
                answer["moves"] = moves
            }
            cases.append(.init(["steps": script], answer))
        }
        SharedAnswers.check("window", "splits", cases)

        let sizes: [[Double]] = [[1000, 600], [600, 1000], [500, 500], [0, 0], [1, 2]]
        SharedAnswers.check(
            "window", "best-fit",
            sizes.map { size in
                .init(size, SplitTree<Pane>.Direction.bestFit(for: CGSize(width: size[0], height: size[1])) == .right ? "right" : "down")
            })
    }

    // MARK: Which island a new tab joins

    func testNewTabGroup() {
        let a = UUID()
        let b = UUID()
        let islands: [(String, UUID?)] = [("none", nil), ("a", a), ("b", b)]
        func name(_ id: UUID) -> String { id == a ? "a" : "b" }
        var cases: [SharedAnswers.Case] = []
        for opening in ["here", "folder"] {
            for (anchorName, anchor) in islands {
                for (focusedName, focused) in islands {
                    for (boundName, bound) in islands {
                        for takes in [nil, true, false] as [Bool?] {
                            for outside in [false, true] {
                                let placement = NewTabGroup.placement(
                                    opening: opening == "here" ? .here : .folder, anchor: anchor, focused: focused, bound: bound,
                                    takesNewTabs: takes, hasTabOutside: outside)
                                let said: String =
                                    switch placement {
                                    case .loose: "loose"
                                    case .join(let id): "join \(name(id))"
                                    case .ask(let id): "ask \(name(id))"
                                    }
                                let input: [String: Any] = [
                                    "opening": opening, "anchor": anchorName, "focused": focusedName, "bound": boundName,
                                    "takesNewTabs": takes.map { $0 as Any } ?? NSNull(), "hasTabOutside": outside,
                                ]
                                cases.append(.init(input, said))
                            }
                        }
                    }
                }
            }
        }
        SharedAnswers.check("window", "new-tab-group", cases)
    }

    // MARK: The strip

    /// Each script begins with no tab. A step, tabs and islands by name:
    /// `["new", tab, anchor?, island?, folder?]` opens one after `anchor`
    /// (joining `island`), `["pin", tab]`, `["unpin", tab]`, `["remove",
    /// tab]`, `["select", tab]`, `["move", tab, target]`, `["moveBy", tab,
    /// places]`, `["group", [tabs], island, folder?]`, `["add", [tabs],
    /// island]`, `["leave", [tabs]]`, `["ungroup", island]`, `["moveGroup",
    /// island, before]`, `["collapse", island]`, `["expand", island]`,
    /// `["stash", island]`, `["unstash", island]`, `["focus", island?]`,
    /// `["selectDrawn", index]`, `["adjacent", by]`, `["reveal", tab]`,
    /// `["mark", tab]`, `["placement", opening, anchor?, folder?]`,
    /// `["hidden", [tabs]]`.
    static let stripScripts: [[[Any]]] = [
        [["new", "a"], ["new", "b", "a"], ["new", "c", "a"], ["new", "d", "c"]],
        [["new", "a"], ["new", "b", "a"], ["new", "c", "b"], ["pin", "c"], ["pin", "b"], ["new", "d", "b"], ["new", "e", "c"], ["unpin", "c"]],
        [["new", "a"], ["new", "b", "a"], ["new", "c", "b"], ["select", "a"], ["remove", "a"], ["select", "c"], ["remove", "c"], ["remove", "b"]],
        [["new", "a"], ["new", "b", "a"], ["new", "c", "b"], ["select", "b"], ["remove", "b"]],
        [["new", "a"], ["new", "b", "a"], ["new", "c", "b"], ["new", "d", "c"], ["move", "a", "c"], ["move", "d", "a"], ["moveBy", "b", 2], ["moveBy", "b", -9]],
        [["new", "a"], ["new", "b", "a"], ["new", "c", "b"], ["pin", "a"], ["move", "b", "a"], ["moveBy", "a", 3], ["moveBy", "c", -5]],
        [["new", "a"], ["new", "b", "a"], ["new", "c", "b"], ["new", "d", "c"], ["group", ["b", "c"], "G"], ["new", "e", "b"], ["new", "f", "c", "G"]],
        [["new", "a"], ["new", "b", "a"], ["new", "c", "b"], ["new", "d", "c"], ["group", ["a", "c"], "G"], ["group", ["d"], "H"], ["add", ["b"], "H"]],
        [["new", "a"], ["new", "b", "a"], ["new", "c", "b"], ["pin", "a"], ["group", ["a", "b"], "G"], ["pin", "b"]],
        [["new", "a"], ["new", "b", "a"], ["new", "c", "b"], ["group", ["a", "b"], "G"], ["leave", ["a"]], ["leave", ["b"]], ["group", ["c"], "H"], ["ungroup", "H"]],
        [["new", "a"], ["new", "b", "a"], ["new", "c", "b"], ["new", "d", "c"], ["group", ["a", "b"], "G"], ["group", ["c"], "H"], ["moveGroup", "H", "G"], ["moveGroup", "G", "G"]],
        [
            ["new", "a"], ["new", "b", "a"], ["new", "c", "b"], ["group", ["a", "b"], "G"], ["select", "b"], ["collapse", "G"], ["adjacent", 1], ["adjacent", -1], ["expand", "G"], ["selectDrawn", 9],
            ["selectDrawn", 0],
        ],
        [["new", "a"], ["new", "b", "a"], ["new", "c", "b"], ["group", ["a", "b"], "G"], ["select", "a"], ["stash", "G"], ["hidden", ["a", "b", "c"]], ["unstash", "G"]],
        [
            ["new", "a"], ["new", "b", "a"], ["new", "c", "b"], ["new", "d", "c"], ["group", ["b", "c"], "G"], ["focus", "G"], ["adjacent", 1], ["adjacent", 1], ["hidden", ["a", "b", "d"]],
            ["reveal", "d"],
        ],
        [["new", "a"], ["new", "b", "a"], ["group", ["a", "b"], "G"], ["collapse", "G"], ["stash", "G"], ["reveal", "a"]],
        [
            ["new", "a"], ["new", "b", "a"], ["group", ["a"], "G", "/work/shop"], ["placement", "here", "a", "/work/shop"], ["placement", "folder", "b", "/work/shop/web"],
            ["placement", "folder", "b", "/work/shopping"], ["placement", "here", "b", "/work/shop"],
        ],
        [["new", "a"], ["new", "b", "a"], ["group", ["a", "b"], "G"], ["placement", "here", "a", NSNull()], ["focus", "G"], ["placement", "here", NSNull(), NSNull()]],
        [
            ["new", "a"], ["new", "b", "a"], ["new", "c", "b"], ["group", ["a"], "G", "/w"], ["group", ["b"], "H", "/w/x"], ["placement", "folder", "c", "/w/x/y"], ["stash", "H"],
            ["placement", "folder", "c", "/w/x/y"],
        ],
        [["new", "a"], ["new", "b", "a"], ["new", "c", "b"], ["mark", "a"], ["mark", "c"], ["mark", "a"], ["mark", "b"], ["select", "a"]],
        [
            ["new", "a"], ["new", "b", "a"], ["new", "c", "b"], ["new", "d", "c"], ["new", "e", "d"], ["new", "f", "e"], ["new", "g", "f"], ["new", "h", "g"], ["new", "i", "h"], ["new", "j", "i"],
            ["group", ["a"], "G1"], ["group", ["b"], "G2"], ["group", ["c"], "G3"], ["group", ["d"], "G4"], ["group", ["e"], "G5"], ["group", ["f"], "G6"], ["group", ["g"], "G7"],
            ["group", ["h"], "G8"], ["group", ["i"], "G9"],
        ],
        [["new", "a"], ["new", "b", "a"], ["new", "c", "b"], ["group", ["b"], "G"], ["new", "d", "b", "G"], ["new", "e", "a", "G"], ["remove", "b"], ["remove", "d"], ["remove", "e"]],
    ]

    func testStrip() {
        var cases: [SharedAnswers.Case] = []
        for script in Self.stripScripts {
            let store = TabStore()
            var tabs: [String: Tab] = [:]
            var islands: [String: TabGroup] = [:]
            func tab(_ value: Any) -> Tab? { (value as? String).flatMap { tabs[$0] } }
            func members(_ value: Any) -> [Tab] { (value as! [String]).compactMap { tabs[$0] } }
            var steps: [Any] = []
            for step in script {
                let verb = step[0] as! String
                func at(_ index: Int) -> Any { index < step.count ? step[index] : NSNull() }
                var said: Any? = nil
                switch verb {
                case "new":
                    let made = Tab(terminal: TerminalView())
                    made.workingDirectory = at(4) as? String
                    tabs[step[1] as! String] = made
                    store.insert(made, after: tab(at(2)), joining: (at(3) as? String).flatMap { islands[$0]?.id })
                case "pin": tab(step[1]).map { store.setPinned($0, true) }
                case "unpin": tab(step[1]).map { store.setPinned($0, false) }
                case "remove": tab(step[1]).map { store.remove($0) }
                case "select": tab(step[1]).map { store.select($0) }
                case "move": if let a = tab(step[1]), let b = tab(step[2]) { store.move(a, to: b) }
                case "moveBy": tab(step[1]).map { store.move($0, by: step[2] as! Int) }
                case "group": islands[step[2] as! String] = store.addToNewGroup(members(step[1]), name: step[2] as? String, folder: at(3) as? String)
                case "add": if let group = islands[step[2] as! String] { store.add(members(step[1]), to: group) }
                case "leave": store.removeFromGroup(members(step[1]))
                case "ungroup": islands[step[1] as! String].map { store.ungroup($0) }
                case "moveGroup": if let a = islands[step[1] as! String], let b = islands[step[2] as! String] { store.move(a, before: b) }
                case "collapse": islands[step[1] as! String].map { store.setCollapsed($0, true) }
                case "expand": islands[step[1] as! String].map { store.setCollapsed($0, false) }
                case "stash": islands[step[1] as! String].map { store.stash($0) }
                case "unstash": islands[step[1] as! String].map { store.restore($0) }
                case "focus": store.setFocused((at(1) as? String).flatMap { islands[$0] })
                case "selectDrawn": store.select(drawnIndex: step[1] as! Int)
                case "adjacent": store.selectAdjacent(step[1] as! Int)
                case "reveal": tab(step[1]).map { store.reveal($0) }
                case "mark": tab(step[1]).map { store.toggleMultiSelection($0) }
                case "placement":
                    let opening: NewTabGroup.Opening = (step[1] as! String) == "here" ? .here : .folder
                    let placement = store.placementForNewTab(opening, after: tab(at(2)), in: at(3) as? String)
                    let name = { (id: UUID) in islands.first { $0.value.id == id }?.key ?? "?" }
                    said =
                        switch placement {
                        case .loose: "loose"
                        case .join(let id): "join \(name(id))"
                        case .ask(let id): "ask \(name(id))"
                        }
                case "hidden": said = store.hiddenSummary(members(step[1]))
                default: XCTFail("no step \(verb)")
                }
                var state = Self.state(store, tabs, islands)
                if let said { state["said"] = said }
                steps.append(state)
            }
            cases.append(.init(["steps": script], steps))
        }
        SharedAnswers.check("window", "strip", cases)
    }

    /// What the store holds: its tabs in order (`!` pinned, `@island`), the
    /// selected and the marked, the islands in the order they were made, the
    /// strip's pieces, the tabs drawn and the island focused.
    static func state(_ store: TabStore, _ tabs: [String: Tab], _ islands: [String: TabGroup]) -> [String: Any] {
        func name(_ tab: Tab) -> String { tabs.first { $0.value === tab }?.key ?? "?" }
        func island(_ id: UUID?) -> String? { islands.first { $0.value.id == id }?.key }
        let order = store.tabs.map { tab in
            name(tab) + (tab.isPinned ? "!" : "") + (island(tab.groupID).map { "@\($0)" } ?? "")
        }
        let groups = store.groups.map { group in
            [island(group.id) ?? "?", group.color.rawValue, group.isCollapsed, group.isStashed, group.folder.map { $0 as Any } ?? NSNull()] as [Any]
        }
        let strip = store.strip.map { piece -> String in
            switch piece {
            case .loose(let tab): name(tab)
            case .group(let group, let run): "\(island(group.id) ?? "?"):" + run.map(name).joined(separator: ",")
            }
        }
        return [
            "tabs": order,
            "selected": store.selected.map { name($0) as Any } ?? NSNull(),
            "marked": store.tabs.filter { store.isMarked($0) }.map(name),
            "groups": groups,
            "strip": strip,
            "drawn": store.drawnTabs.map(name),
            "focused": island(store.focusedGroupID).map { $0 as Any } ?? NSNull(),
        ]
    }
}
