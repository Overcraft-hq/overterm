import XCTest

@testable import Overterm

/// The task board's records, `Tests/Answers/tasks`: read, changed and put
/// away as `overterm-tasks` does (docs/rust-answers.md).
@MainActor
final class TaskAnswerTests: XCTestCase {
    private func maybe(_ value: Any?) -> Any { value ?? NSNull() }

    private func date(_ second: Int) -> Date { Date(timeIntervalSince1970: TimeInterval(1_798_000_000 + second)) }

    private func json(_ record: TaskRecord) throws -> Any {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        return try JSONSerialization.jsonObject(with: encoder.encode(record))
    }

    /// One record as the file may have it: what it says, and what is written for it.
    func testARecord() throws {
        let whole: [String: Any] = [
            "worktree": "/r/shop-wt-a", "repo": "/r/shop", "branch": "feat/a", "base": "main", "task": "Kupon ekle\nsepette",
            "agent": "claude", "session": "0b3c4d5e-1111-4222-8333-944445555666", "pullRequest": ["number": 7, "state": "draft"], "comparison": "c1",
            "kept": true, "archived": ["date": "2026-12-01T10:00:00Z", "head": "abc", "committed": true],
            "startedByAgent": ["agent": "Claude", "pane": "p", "checkout": "/r/shop"], "created": "2026-12-01T09:00:00Z",
            "updated": "2026-12-01T10:00:00Z",
        ]
        var inputs: [[String: Any]] = [whole, ["worktree": "/r/a"], ["branch": "feat/a"], [:]]
        for key in whole.keys.sorted() where key != "worktree" {
            var without = whole
            without[key] = nil
            inputs.append(without)
            for odd in [NSNull(), 7, "odd", ["odd": 1]] as [Any] where !["repo", "branch", "base", "task"].contains(key) {
                without[key] = odd
                inputs.append(without)
            }
        }
        for (key, odd) in [
            ("task", ""), ("task", "  \n"), ("task", "\n\n  second  \nthird"), ("task", "\r\nwindows\r\nlines"), ("agent", "codex"), ("agent", "opencode"),
            ("agent", "pi"), ("agent", "gemini"), ("agent", "aider"), ("agent", "Claude"),
            ("archived", ["date": "2026-12-01T10:00:00Z", "committed": false]), ("pullRequest", ["number": 1, "state": "queued"]),
        ] as [(String, Any)] {
            var changed = whole
            changed[key] = odd
            inputs.append(changed)
        }
        for state in ["open", "merged", "closed"] {
            var changed = whole
            changed["pullRequest"] = ["number": 9, "state": state]
            inputs.append(changed)
        }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        SharedAnswers.check(
            "tasks", "record",
            try inputs.map { input in
                let data = try JSONSerialization.data(withJSONObject: input)
                guard let record = try? decoder.decode(TaskRecord.self, from: data) else { return .init(input, NSNull()) }
                return .init(
                    input,
                    [
                        "title": record.title, "isArchived": record.isArchived, "isAnAgents": record.startedByAgent != nil, "written": try json(record),
                    ])
            })
    }

    func testTheWorktreeAroundAFolder() {
        let worktrees = ["/r/shop", "/r/shop/.worktrees/a", "/r/shop/.worktrees/ab", "/q", "/"]
        var cases: [SharedAnswers.Case] = []
        for folder in ["/r/shop", "/r/shop/src", "/r/shop/.worktrees/a", "/r/shop/.worktrees/a/src/x", "/r/shop/.worktrees/abc", "/r/shop-2", "/r", "/q/", "/z"] {
            for among in [worktrees, Array(worktrees.prefix(4)), []] {
                cases.append(.init(["folder": folder, "worktrees": among], maybe(TaskRecord.worktree(containing: folder, among: among))))
            }
        }
        SharedAnswers.check("tasks", "around", cases)
    }

    func testPuttingAway() {
        var cases: [SharedAnswers.Case] = []
        for (branch, isMain) in [("feat/a", false), (nil, false), ("main", true)] as [(String?, Bool)] {
            for uncommitted in [0, 1, 12] {
                for (command, frees) in [(nil, nil), ("make down", "Frees 1.2 GB.")] as [(String?, String?)] {
                    let facts = TaskArchive.Facts(
                        name: "shop-a", branch: branch, isMain: isMain, uncommitted: uncommitted, archiveCommand: command, frees: frees)
                    let question = TaskArchive.question(facts)
                    let input: [String: Any] = [
                        "branch": maybe(branch), "isMain": isMain, "uncommitted": uncommitted, "command": maybe(command), "frees": maybe(frees),
                    ]
                    let answer: [String: Any] = [
                        "refusal": maybe(TaskArchive.refusal(facts, commit: false)),
                        "refusalCommitting": maybe(TaskArchive.refusal(facts, commit: true)), "title": question.title, "detail": question.detail,
                        "box": maybe(TaskArchive.commitBox(facts)),
                    ]
                    cases.append(.init(input, answer))
                }
            }
        }
        SharedAnswers.check("tasks", "archive", cases)
        SharedAnswers.check(
            "tasks", "archive-message",
            ["", "Kupon", "Kupon\nsepette", "\n  Kupon "].map { task in
                .init(["task": task], TaskArchive.commitMessage(TaskRecord(worktree: "/a", repo: "/r", branch: "feat/a", task: task)))
            } + [.init(["task": NSNull()], TaskArchive.commitMessage(nil))])
        SharedAnswers.check(
            "tasks", "place",
            [[], ["/r/shop-a"], ["/r/shop-a", "/r/shop-a-2"], ["/r/shop-a", "/r/shop-a-3"], ["/r/shop-a-2"]].map { (taken: [String]) in
                .init(["before": "/r/shop-a", "taken": taken], TaskArchive.restorePath(original: "/r/shop-a", exists: taken.contains))
            })
    }

    /// A row a worktree, in its column.
    func testTheBoard() throws {
        let marks: [(String, TabActivity.Mark)] = [("none", .none), ("done", .done), ("failed", .failed), ("waiting", .waiting)]
        let states = ["open", "draft", "merged", "closed"]
        var seed: UInt64 = 61
        func below(_ count: Int) -> Int {
            seed = seed &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407
            return Int((seed >> 33) % UInt64(count))
        }
        func pullRequest() -> [String: Any]? { below(3) == 0 ? ["number": below(9), "state": states[below(4)]] : nil }
        func reference(_ found: [String: Any]?) -> TaskRecord.PullRequestRef? {
            found.map { .init(number: $0["number"] as! Int, state: .init(rawValue: $0["state"] as! String)!) }
        }
        var asked: Set<String> = []
        var cases: [SharedAnswers.Case] = []
        for _ in 0..<120 {
            var tasks: [[String: Any]] = []
            for (index, name) in ["a", "b", "c", "d"].prefix(below(5)).enumerated() {
                var task: [String: Any] = ["name": name, "pullRequest": maybe(pullRequest())]
                task["text"] = ["", "Kupon\nx"][below(2)]
                task["isArchived"] = below(5) == 0
                // Each at its own second: two alike have no order.
                task["created"] = (index * 7 + 3) % 5
                tasks.append(task)
            }
            var worktrees: [[String: Any]] = []
            for name in ["a", "c", "e"] where below(2) == 0 {
                let branch: String? = below(4) == 0 ? nil : "by-hand/\(name)"
                worktrees.append(["name": name, "branch": maybe(branch), "pullRequest": maybe(pullRequest())])
            }
            var tabs: [[String: Any]] = []
            let folders = ["/r/shop-a", "/r/shop-a/src", "/r/shop-b", "/r/shop-c/x", "/r/shop-e", "/r"]
            for id in 0..<below(5) {
                tabs.append(["id": id, "folder": folders[below(6)], "mark": marks[below(4)].0, "isWorking": below(3) == 0])
            }
            // Of two tabs that are alike in one worktree, nobody says which leads.
            let alike = tabs.map { "\(String(($0["folder"] as! String).prefix(9))) \($0["mark"]!) \($0["isWorking"]!)" }
            guard Set(alike).count == alike.count else { continue }
            let input: [String: Any] = ["tasks": tasks, "worktrees": worktrees, "tabs": tabs]
            let text = String(decoding: try JSONSerialization.data(withJSONObject: input, options: .sortedKeys), as: UTF8.self)
            guard asked.insert(text).inserted else { continue }
            let ids = tabs.map { _ in UUID() }
            let rows = TaskBoard.rows(
                records: tasks.map { task in
                    let name = task["name"] as! String
                    var record = TaskRecord(
                        worktree: "/r/shop-\(name)", repo: "/r/shop", branch: "feat/\(name)", task: task["text"] as! String,
                        pullRequest: reference(task["pullRequest"] as? [String: Any]), created: date(task["created"] as! Int))
                    if task["isArchived"] as! Bool { record.archived = .init(date: date(9)) }
                    return record
                },
                worktrees: worktrees.map {
                    .init(path: "/r/shop-\($0["name"]!)", branch: $0["branch"] as? String, pullRequest: reference($0["pullRequest"] as? [String: Any]))
                },
                tabs: tabs.enumerated().map { index, tab in
                    .init(
                        id: ids[index], directory: tab["folder"] as! String, mark: marks.first { $0.0 == tab["mark"] as! String }!.1,
                        working: tab["isWorking"] as! Bool)
                })
            // Rows by hand have no date to be in order by.
            let answer = rows.map { row -> [String: Any] in
                let tab: Int? = row.tab.flatMap { id in ids.firstIndex(of: id) }
                var said: [String: Any] = ["worktree": row.worktree, "branch": row.branch, "title": row.title, "column": row.column.title]
                said["tab"] = maybe(tab)
                said["tabs"] = row.tabs
                said["pullRequest"] = maybe(row.pullRequest?.number)
                said["isTask"] = row.record != nil
                return said
            }
            cases.append(.init(input, answer))
        }
        SharedAnswers.check("tasks", "board", cases)
    }

    /// Days with the board: each step is taken at its own second.
    func testSteps() throws {
        var scripts: [[[String: Any]]] = [
            // An archived task's place is free: another task takes it.
            [
                ["do": "begin", "name": "a", "text": "first"], ["do": "archive", "name": "a"], ["do": "begin", "name": "a", "text": "second"],
            ]
        ]
        var seed: UInt64 = 184
        func below(_ count: Int) -> Int {
            seed = seed &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407
            return Int((seed >> 33) % UInt64(count))
        }
        func one<T>(_ of: [T]) -> T { of[below(of.count)] }
        for _ in 0..<80 {
            var archived: Set<String> = []
            var steps: [[String: Any]] = []
            for _ in 0..<(4 + below(12)) {
                let name = one(["a", "b", "c"])
                switch below(8) {
                case 0, 1:
                    guard !archived.contains(name) else { continue }
                    steps.append([
                        "do": "begin", "name": name, "text": one(["", "Kupon\nx"]), "comparison": one([NSNull(), "1", "2"] as [Any]),
                        "agent": one([NSNull(), "claude", "codex"] as [Any]),
                    ])
                case 2: steps.append(["do": "agent", "name": name, "agent": one(["claude", "codex"]), "session": one([NSNull(), "s1", "s2"] as [Any])])
                case 3: steps.append(["do": "pullRequest", "name": name, "number": below(2), "state": one(["open", "draft", "merged", "closed"])])
                case 4:
                    guard !archived.contains(name) else { continue }
                    steps.append(["do": "keep", "name": name])
                case 5:
                    guard archived.isEmpty else { continue }
                    archived.insert(name)
                    steps.append(["do": "archive", "name": name])
                case 6:
                    guard archived.remove(name) != nil else { continue }
                    steps.append(["do": "restore", "name": name])
                default: steps.append(["do": "prune", "gone": ["/r/shop-\(name)"]])
                }
            }
            scripts.append(steps)
        }
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("ot-task-answers-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        var asked: Set<String> = []
        var cases: [SharedAnswers.Case] = []
        for (index, steps) in scripts.enumerated() where !steps.isEmpty {
            let text = String(decoding: try JSONSerialization.data(withJSONObject: steps, options: .sortedKeys), as: UTF8.self)
            guard asked.insert(text).inserted else { continue }
            let file = folder.appendingPathComponent("\(index).json")
            let records = TaskRecords(file: file)
            for (second, step) in steps.enumerated() { take(step, records, date(second)) }
            // As the file has them.
            cases.append(.init(["steps": steps], try TaskRecords(file: file).records.map(json)))
        }
        SharedAnswers.check("tasks", "steps", cases)
    }

    private func take(_ step: [String: Any], _ records: TaskRecords, _ now: Date) {
        let name = step["name"] as? String ?? ""
        let worktree = "/r/shop-\(name)"
        func text(_ key: String) -> String? { step[key] as? String }
        switch text("do") {
        case "begin":
            records.started(
                TaskRecord(
                    worktree: worktree, repo: "/r/shop", branch: "feat/\(name)", task: text("text") ?? "", agent: text("agent").flatMap(Agent.init(rawValue:)),
                    comparison: text("comparison"), created: now))
        case "agent": records.noteAgent(Agent(rawValue: text("agent")!)!, session: text("session"), in: worktree + "/src", now: now)
        case "pullRequest":
            let found = TaskRecord.PullRequestRef(number: step["number"] as! Int, state: .init(rawValue: text("state")!)!)
            records.notePullRequests(["feat/\(name)": found], repo: "/r/shop", now: now)
        case "keep": records.keep(worktree, now: now)
        case "archive":
            if let record = records.record(for: worktree), !record.isArchived { records.archive(record, head: "abc", committed: false, now: now) }
        case "restore":
            if let record = records.record(for: worktree), record.isArchived { records.restore(record, at: worktree, now: now) }
        default:
            let gone = step["gone"] as? [String] ?? []
            records.pruneGone { !gone.contains($0) }
        }
    }
}
