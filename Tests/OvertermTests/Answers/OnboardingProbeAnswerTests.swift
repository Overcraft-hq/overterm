import XCTest

@testable import Overterm

/// Where an agent's CLI is, and what the setup check finds, for the Rust
/// side (`SharedAnswers`, docs/rust-answers.md): `AgentFinder` and
/// `SetupProbe.facts` over made-up PATHs and an injected disk — every path
/// they would look at recorded, none in a folder macOS guards.
final class OnboardingProbeAnswerTests: XCTestCase {
    static let home = "/Users/someone"

    static func result(_ result: AgentFinder.Result) -> Any {
        switch result {
        case .found(let url, let onPath): ["path": url.path, "onPath": onPath]
        case .missing: "missing"
        case .unknown: "unknown"
        }
    }

    static let finds: [(String, String?, [String])] = [
        ("codex", "/usr/bin:/opt/homebrew/bin:\(home)/.bun/bin", ["\(home)/.bun/bin/codex"]), ("gemini", "/usr/bin:/bin", ["/usr/bin/git"]),
        ("claude", nil, ["\(home)/.local/bin/claude"]), ("claude", "/usr/bin:/bin", ["\(home)/.claude/local/claude"]),
        ("claude", "/usr/bin:\(home)/.local/bin", ["\(home)/.local/bin/claude", "\(home)/.claude/local/claude"]),
        ("codex", "\(home)/Documents/bin:\(home)/Library/Mobile Documents/x:/usr/local/bin", ["\(home)/Documents/bin/codex", "/usr/local/bin/codex"]),
        ("claude", "\(home)/Desktop", ["\(home)/Desktop/claude", "\(home)/Downloads/claude"]), ("pi", "", []), ("opencode", "::/a::/b/", ["/b/opencode"]),
        ("claude", "/opt/homebrew/bin", ["/opt/homebrew/bin/claude"]),
        ("codex", "\(home)/Documents/../bin", ["\(home)/bin/codex", "\(home)/Documents/../bin/codex"]),
        ("gemini", "\(home)/DocumentsX:/x", ["\(home)/DocumentsX/gemini"]), ("claude", "/x", ["/usr/local/bin/claude", "\(home)/.bun/bin/claude"]),
    ]

    func testAgentFinder() {
        var cases: [SharedAnswers.Case] = []
        for (name, path, executables) in Self.finds {
            let agent = Agent(rawValue: name)!
            var asked: [String] = []
            let result = AgentFinder.find(
                agent, environment: path.map { ["PATH": $0] }, home: Self.home,
                isExecutable: { candidate in
                    asked.append(candidate)
                    return executables.contains(candidate)
                })
            let warning = AgentFinder.warning(agent, result)
            cases.append(
                .init(
                    ["agent": name, "path": path as Any? ?? NSNull(), "executables": executables],
                    [
                        "result": Self.result(result), "asked": asked, "pickerNote": result.pickerNote as Any? ?? NSNull(), "notFound": result.isNotFound,
                        "warning": warning.map { [$0.title, $0.detail] } as Any? ?? NSNull(),
                    ]))
        }
        SharedAnswers.check("onboarding", "agent-finder", cases)
        SharedAnswers.check(
            "onboarding", "known-paths", Agent.allCases.map { .init($0.rawValue, AgentFinder.knownPaths(for: $0, home: Self.home)) })
        let paths = [
            "\(Self.home)/Desktop", "\(Self.home)/Desktop/", "\(Self.home)/Desktop/x", "\(Self.home)/DesktopX", "\(Self.home)/Library/Mobile Documents/a",
            "\(Self.home)/Library/Mobile", "\(Self.home)/x/../Documents/y", "\(Self.home)/Documents/../z", "\(Self.home)//Downloads", "/Users/other/Desktop",
            "\(Self.home)/./Documents", "\(Self.home)/Documents/./", "", "relative/Desktop",
        ]
        SharedAnswers.check("onboarding", "is-protected", paths.map { .init($0, SetupProbe.isProtected($0, home: Self.home)) })
    }

    nonisolated(unsafe) static let probes: [[String: Any]] = [
        ["path": NSNull(), "exists": [String](), "executables": [String](), "gh": NSNull(), "geminiVariable": false],
        [
            "path": "/usr/bin:/opt/homebrew/bin:\(home)/.local/bin", "exists": ["\(home)/.claude/projects", "/Library/Developer/CommandLineTools"],
            "executables": ["\(home)/.local/bin/claude", "/opt/homebrew/bin/gh", "/opt/homebrew/bin/codex"], "gh": "/opt/homebrew/bin/gh",
            "geminiVariable": false,
        ],
        [
            "path": "\(home)/Documents/bin:/usr/bin", "exists": ["\(home)/.codex/sessions", "/var/db/xcode_select_link", AgentLaunchFiles.geminiSystemDefaults],
            "executables": ["\(home)/Documents/bin/gh", "\(home)/Documents/bin/pi", "/usr/bin/opencode"], "gh": NSNull(), "geminiVariable": false,
        ],
        [
            "path": "/usr/bin", "exists": ["/Applications/Xcode.app"], "executables": ["\(home)/.bun/bin/claude"], "gh": "/usr/local/bin/gh",
            "geminiVariable": true,
        ],
        ["path": "", "exists": [String](), "executables": ["/usr/bin/gh"], "gh": NSNull(), "geminiVariable": false],
    ]

    func testSetupProbe() {
        let places = SetupProbe.Places(home: Self.home, claudeProjects: "\(Self.home)/.claude/projects", codexSessions: "\(Self.home)/.codex/sessions")
        var cases: [SharedAnswers.Case] = []
        for probe in Self.probes {
            let exists = Set(probe["exists"] as! [String])
            let executables = Set(probe["executables"] as! [String])
            var looked: [String] = []
            let facts = SetupProbe.facts(
                environment: (probe["path"] as? String).map { ["PATH": $0] }, gh: (probe["gh"] as? String).map { URL(fileURLWithPath: $0) }, places: places,
                exists: { path in
                    looked.append("exists \(path)")
                    return exists.contains(path)
                },
                isExecutable: { path in
                    looked.append("executable \(path)")
                    return executables.contains(path)
                }, geminiVariable: probe["geminiVariable"] as! Bool)
            var agents: [String: Any] = [:]
            for (agent, result) in facts.agents { agents[agent.rawValue] = Self.result(result) }
            cases.append(
                .init(
                    probe,
                    [
                        "shellAnswered": facts.shellAnswered, "agents": agents, "usedBefore": facts.usedBefore.map(\.rawValue).sorted(),
                        "developerTools": facts.developerTools, "gh": facts.gh?.path as Any? ?? NSNull(), "ghOnPath": facts.ghOnPath?.path as Any? ?? NSNull(),
                        "gemini": facts.geminiSystemDefaults, "looked": looked,
                    ]))
        }
        SharedAnswers.check("onboarding", "setup-probe", cases)
    }
}
