import XCTest

@testable import Overterm

/// What a new task begins with, `Tests/Answers/tasks`: the fields as they
/// are typed, a port block and a preset, as `overterm-tasks` has them.
final class TaskSetupAnswerTests: XCTestCase {
    private func maybe(_ value: Any?) -> Any { value ?? NSNull() }

    private func json(_ value: some Encodable) throws -> Any {
        try JSONSerialization.jsonObject(with: JSONEncoder().encode(value))
    }

    func testWhatIsTyped() {
        let typed = [
            "", " ", ".env", " .env, .env.local\nconfig/dev.json,, .env ", "a b,c", "API_PORT, PORT DB_PORT\nAPI_PORT", "--model opus \n\n --verbose ",
            "a\r\nb\rc", "a\u{2028}b", ",,\n",
        ]
        SharedAnswers.check("tasks", "paths", typed.map { .init(["typed": $0], TaskSetup.paths($0)) })
        SharedAnswers.check("tasks", "variables", typed.map { .init(["typed": $0], TaskPorts.variables($0)) })
        SharedAnswers.check("tasks", "arguments-line", typed.map { .init(["typed": $0], TaskPreset.argumentsLine($0)) })
        let commands = ["npm run dev", "  npm run dev ", String(repeating: "x", count: 40), String(repeating: "x", count: 41), ""]
        SharedAnswers.check("tasks", "run-title", commands.map { .init(["command": $0], TaskScripts.runTitle($0)) })
        let paths = [
            ".env", "a/b", "../x", "/etc/hosts", "~/.ssh/config", "~x", "a/../../x", "", ".", "a/./b", ".git", ".git/config", ".github/x", "a/.git",
        ]
        SharedAnswers.check("tasks", "path-problem", paths.map { .init(["path": $0], maybe(TaskSetupCopy.pathProblem($0))) })
        let texts = ["", "x", "{{branch}} on {{base}}", "{{{branch}}}", "{{ branch }} {{other}}", "{{branch}", "{{branch}}{{branch}}", "{{"]
        SharedAnswers.check("tasks", "filled", texts.map { .init(["text": $0], TaskPreset.fill($0, branch: "feat/a", base: "main")) })
        let names = ["", " ", "Bug fix", "a\nb", String(repeating: "x", count: 60), String(repeating: "x", count: 61)]
        SharedAnswers.check("tasks", "preset-name", names.map { .init(["name": $0], maybe(TaskPreset.nameProblem($0))) })
    }

    func testASetup() throws {
        var cases: [SharedAnswers.Case] = []
        let files: [[String: Any]] = [
            [:], ["copy": [".env"], "command": "npm ci"], ["command": "a\nb"], ["run": "a\nb"], ["archive": "a\nb", "ports": ["enabled": true, "size": 1]],
            ["ports": ["enabled": true]], ["ports": ["enabled": true, "size": 1]], ["ports": ["enabled": true, "size": 101]], ["ports": ["size": 1]],
            ["ports": ["enabled": true, "size": 2, "variables": ["API", "DB"]]], ["ports": ["enabled": true, "size": 3, "variables": ["API", "DB"]]],
            ["ports": ["enabled": true, "variables": ["API", "1DB"]]], ["ports": ["enabled": true, "variables": ["OVERTERM_X"]]],
            ["run": "npm run dev", "archive": "docker compose down", "ports": ["enabled": true, "size": 20, "variables": ["API"]]],
        ]
        for file in files {
            let setup = try JSONDecoder().decode(TaskSetup.self, from: JSONSerialization.data(withJSONObject: file))
            let answer: [String: Any] = ["written": try json(setup), "problem": maybe(setup.problem), "isEmpty": setup.isEmpty]
            cases.append(.init(file, answer))
        }
        SharedAnswers.check("tasks", "setup", cases)
    }

    func testAPortBlock() throws {
        var cases: [SharedAnswers.Case] = []
        for (start, size, variables) in [(42000, 10, []), (42010, 3, ["API", "DB"]), (42020, 2, ["API", "DB", "X"])] as [(Int, Int, [String])] {
            let block = TaskPortBlock(worktree: "/r/shop-a", repo: "/r/shop", name: "feat/a", start: start, size: size, variables: variables)
            let named = (start...(start + size)).map { maybe(block.variable(for: $0)) }
            let answer: [String: Any] = [
                "environment": block.environment, "span": block.span, "variables": named, "summary": maybe(TaskPortAllocation.summary([block])),
            ]
            cases.append(.init(try json(block), answer))
        }
        SharedAnswers.check("tasks", "block", cases)

        var free: [SharedAnswers.Case] = []
        for (size, taken, busy) in [
            (10, [], []), (10, [[100, 109]], []), (10, [[115, 120], [100, 109]], []), (5, [[115, 120], [100, 109]], []), (10, [], [103, 117]),
            (10, [], [109, 119, 129]), (30, [[110, 111]], []), (40, [], []), (41, [], []), (10, [[100, 131]], []), (10, [[90, 105]], [110]),
        ] as [(Int, [[Int]], [Int])] {
            let found = TaskPortAllocation.allocate(size: size, reserved: taken.map { $0[0]...$0[1] }, within: 100...139, isBusy: busy.contains)
            let input: [String: Any] = ["size": size, "taken": taken, "busy": busy]
            free.append(.init(input, maybe(found.map { [$0.lowerBound, $0.upperBound] })))
        }
        SharedAnswers.check("tasks", "free-ports", free)
    }

    func testAPreset() throws {
        let whole: [String: Any] = [
            "name": "Bug fix", "base": "main", "agent": "claude", "arguments": "--model opus", "copy": [".env"], "setupCommand": "npm ci",
            "startStack": true, "kubeContext": "dev", "task": "Fix {{branch}}", "layout": "wide",
        ]
        var files: [[String: Any]] = [whole, ["name": "Spike"], ["base": "main"]]
        for key in whole.keys.sorted() where key != "name" {
            var without = whole
            without[key] = nil
            files.append(without)
        }
        var cases: [SharedAnswers.Case] = []
        for file in files {
            for (offers, contexts) in [(true, ["dev"]), (false, []), (false, nil)] as [(Bool, [String]?)] {
                let input: [String: Any] = ["preset": file, "offers": offers, "contexts": maybe(contexts)]
                guard let preset = try? JSONDecoder().decode(TaskPreset.self, from: JSONSerialization.data(withJSONObject: file)) else {
                    cases.append(.init(input, NSNull()))
                    continue
                }
                let on = preset.applied(defaultBase: "develop", hasCompose: offers, contexts: contexts, layouts: offers ? ["wide"] : [])
                var answer: [String: Any] = ["written": try json(preset), "summary": preset.summary, "notes": on.notes]
                answer["base"] = on.base
                answer["startsStack"] = on.startStack
                answer["context"] = maybe(on.kubeContext)
                answer["layout"] = maybe(on.layout)
                cases.append(.init(input, answer))
            }
        }
        SharedAnswers.check("tasks", "preset", cases)
    }
}
