import XCTest

@testable import OvertermAPI
@testable import OvertermCore

/// The MCP servers the agents' configs name, and the ones added here
/// (`MCPServerConfig`, `TOMLLine`, `MCPAddedServers`), for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md). A case's files are written to a
/// home and a checkout of the test's own; `$CHECKOUT` in them and in the
/// answer stands for the checkout's path.
final class APIMCPConfigAnswerTests: XCTestCase {
    static let homes: [[String: String]] = [
        [
            "checkout/.mcp.json":
                #"{"mcpServers": {"web": {"type": "sse", "url": "https://${HOST}/sse", "headers": {"Authorization": "Bearer ${TOKEN:-none}", "N": 1}}, "files": {"command": "npx", "args": ["-y", "${PKG:-server}", 3], "env": {"ROOT": "${HOME}/x"}}, "broken": {"args": []}, "notdict": 5}}"#,
            "home/.claude.json":
                #"{"mcpServers": {"user": {"type": "http", "url": "http://localhost:${PORT}/mcp"}}, "projects": {"$CHECKOUT": {"mcpServers": {"local": {"command": "./run", "args": ["--a=${MISSING}"]}}}, "/elsewhere": {"mcpServers": {"other": {"command": "x"}}}}}"#,
            "home/.codex/config.toml":
                "model = \"o3\"\n\n[mcp_servers.docs]\ncommand = \"docs-mcp\"\nargs = [\"--port\", \"8080\", 'single', \"esc\\\"aped\\n\"]\nenv = { KEY = \"v\", \"QUOTED.KEY\" = 'q', NUM = 3 }\n\n[mcp_servers.\"my server\"]\nurl = \"https://mcp.test/x\"  # remote\n\n[mcp_servers.docs.env]\nEXTRA = \"e\"\n\n[other.table]\ncommand = \"ignored\"\n\n[[mcp_servers.arr]]\ncommand = \"a\"\nenabled = true\n",
            "home/.config/opencode/opencode.json":
                "{\n  // comments allowed\n  \"mcp\": {\n    \"local\": {\"type\": \"local\", \"command\": [\"bun\", \"x\", \"{env:PKG}\"], \"environment\": {\"K\": \"{env:TOKEN}-{env:NOPE}\"}},\n    \"remote\": {\"type\": \"remote\", \"url\": \"https://{env:HOST}/mcp\", \"headers\": {\"A\": \"b\"},},\n    \"empty\": {\"command\": []},\n  },\n}\n",
            "home/.config/opencode/opencode.jsonc": "{\"mcp\": {\"never\": {\"url\": \"x\"}}}",
            "home/.gemini/settings.json":
                "{\n  /* gemini */\n  \"mcpServers\": {\n    \"g1\": {\"httpUrl\": \"https://$HOST/g\", \"headers\": {\"X\": \"${TOKEN}\"}},\n    \"g2\": {\"url\": \"https://h/sse\"},\n    \"g3\": {\"url\": \"https://h/http\", \"type\": \"HTTP\"},\n    \"g4\": {\"command\": \"python\", \"args\": [\"-m\", \"${MOD:-server}\", \"$UNSET\"], \"env\": {\"A\": \"$TOKEN\"}, \"cwd\": \"${HOME}/g\"},\n    \"g5\": {}\n  }\n}\n",
        ],
        ["home/.claude.json": "not json", "home/.config/opencode/opencode.jsonc": "{\"mcp\": {\"c\": {\"command\": [\"c\"]}}}"],
        ["xdg/opencode/opencode.json": "{\"mcp\": {\"x\": {\"url\": \"https://x\"}}}", "home/.config/opencode/opencode.json": "{\"mcp\": {\"no\": {\"url\": \"n\"}}}"],
        [:],
    ]

    static let environment = ["HOST": "mcp.test", "TOKEN": "t0k", "HOME": "/Users/x", "PORT": "7000", "PKG": "pkg", "MOD": ""]

    static func transport(_ transport: MCPServerConfig.Transport) -> [String: Any] {
        switch transport {
        case .stdio(let command, let args, let env): ["kind": "stdio", "command": command, "args": args, "env": env, "summary": transport.summary]
        case .http(let url, let headers): ["kind": "http", "url": url, "headers": headers, "summary": transport.summary]
        case .sse(let url, let headers): ["kind": "sse", "url": url, "headers": headers, "summary": transport.summary]
        }
    }

    static func server(_ server: MCPServerConfig, checkout: String) -> [String: Any] {
        [
            "name": server.name, "source": server.source.rawValue, "title": server.source.title, "id": server.id,
            "transport": transport(server.transport), "directory": server.directory.map { $0.replacingOccurrences(of: checkout, with: "$CHECKOUT") } ?? NSNull(),
        ]
    }

    func testServersTheAgentsConfigsName() throws {
        var cases: [SharedAnswers.Case] = []
        for (index, files) in Self.homes.enumerated() {
            let base = FileManager.default.temporaryDirectory.appendingPathComponent("answers-\(UUID().uuidString)")
            defer { try? FileManager.default.removeItem(at: base) }
            let checkout = base.appendingPathComponent("checkout")
            try FileManager.default.createDirectory(at: checkout, withIntermediateDirectories: true)
            for (path, text) in files {
                let url = base.appendingPathComponent(path)
                try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
                try text.replacingOccurrences(of: "$CHECKOUT", with: checkout.path).write(to: url, atomically: true, encoding: .utf8)
            }
            var environment = Self.environment
            if index == 2 { environment["XDG_CONFIG_HOME"] = base.appendingPathComponent("xdg").path }
            let found = MCPServerConfig.discover(checkout: checkout, home: base.appendingPathComponent("home"), environment: environment)
            cases.append(
                SharedAnswers.Case(["files": files, "xdg": index == 2], found.map { Self.server($0, checkout: checkout.path) }))
        }
        SharedAnswers.check("api", "mcp-discover", cases)
    }

    static func plain(_ value: Any) -> Any {
        switch value {
        case let text as String: text
        case let list as [Any]: list.map(plain)
        case let table as [String: Any]: table.mapValues(plain)
        default: "\(value)"
        }
    }

    func testThePieces() {
        var cases: [SharedAnswers.Case] = []
        for text in ["no dollars", "$HOST/x", "${HOST}", "${UNSET:-fb}", "${UNSET}", "$UNSET", "${MOD:-x}", "$$HOST", "${a:b}", "$ HOST", "${HOST:-}", "é$HOSTé"] {
            cases.append(SharedAnswers.Case(["expandDollar": text], MCPServerConfig.expandDollar(text, Self.environment)))
        }
        for text in ["plain", "${HOST}", "${UNSET:-a:-b}", "${UNSET}", "x${HOST", "$HOST", "${TOKEN}${HOST}", "${}"] {
            cases.append(SharedAnswers.Case(["expand": text], MCPServerConfig.expand(text, Self.environment)))
        }
        for text in ["mcp_servers.\"my server\".env", "a.'b.c'.d", " a . b ", "", "\"unclosed.x"] {
            cases.append(SharedAnswers.Case(["keyPath": text], TOMLLine.keyPath(text)))
        }
        for line in [
            "a = \"b\"", "a=1", "a = [1, \"x\", [\"n\"]]", "a = { b = \"c\", d = [] }", "a = \"unterminated", "a =", "noequals", "\"q.k\" = 'v'",
            "a = true # note", "a = [\"x\",", "a = { b = ", "a = \"tab\\tq\\\\\"",
        ] {
            cases.append(SharedAnswers.Case(["pair": line], TOMLLine.pair(line).map { [$0.0, Self.plain($0.1)] as [Any] } ?? NSNull()))
        }
        SharedAnswers.check("api", "mcp-pieces", cases)
    }

    func testServersAddedHere() throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("answers-\(UUID().uuidString)/mcp-servers.json")
        defer { try? FileManager.default.removeItem(at: file.deletingLastPathComponent()) }
        let secrets = MemoryMCPSecrets()
        let added = MCPAddedServers(file: file, secrets: secrets)
        let servers = [
            MCPServerConfig(name: "tools", source: .overterm, transport: .stdio(command: "/usr/bin/tool", args: ["--x", "a/b"], env: ["TOKEN": "s3", "EMPTY": ""])),
            MCPServerConfig(name: "remote", source: .overterm, transport: .http(url: "https://mcp.test/v1", headers: ["Authorization": "Bearer h"])),
            MCPServerConfig(name: "stream", source: .overterm, transport: .sse(url: "http://localhost/sse", headers: [:])),
            MCPServerConfig(name: "theirs", source: .claudeUser, transport: .http(url: "x", headers: ["H": "never"])),
        ]
        try added.save(servers)
        func secretsNow() -> [String: String] {
            var out: [String: String] = [:]
            for (server, name) in [("overterm:tools", "TOKEN"), ("overterm:tools", "EMPTY"), ("overterm:remote", "Authorization"), ("claudeUser:theirs", "H")] {
                if let value = secrets.value(server: server, name: name) { out["\(server)|\(name)"] = value }
            }
            return out
        }
        var cases = [
            SharedAnswers.Case(
                ["step": "save"],
                [
                    "file": try String(contentsOf: file, encoding: .utf8), "secrets": secretsNow(),
                    "loaded": added.load().map { Self.server($0, checkout: "/") },
                ])
        ]
        try added.remove(servers[0])
        cases.append(
            SharedAnswers.Case(
                ["step": "remove tools"],
                [
                    "file": try String(contentsOf: file, encoding: .utf8), "secrets": secretsNow(),
                    "loaded": added.load().map { Self.server($0, checkout: "/") },
                ]))
        for text in [
            #"[{"name": "a", "kind": "stdio"}]"#, #"[{"name": "a"}]"#, #"[{"name": "a", "kind": "sse", "url": 5}]"#, #"{"name": "a"}"#,
            #"[{"name": "a", "kind": "weird", "url": "u", "headers": ["H"], "extra": 1}]"#, "",
        ] {
            try text.write(to: file, atomically: true, encoding: .utf8)
            cases.append(SharedAnswers.Case(["stored": text], added.load().map { Self.server($0, checkout: "/") }))
        }
        SharedAnswers.check("api", "mcp-added", cases)
    }
}
