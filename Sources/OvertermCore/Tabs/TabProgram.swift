import SwiftUI

/// The program a pane runs, as its tab's tile shows it: a glyph and a tint
/// for the ones a terminal mostly runs, read from the command its shell
/// said it started (`CommandLedger.running`) — never from the processes.
///
/// A symbol of the system's or a language's two letters: nobody's logo.
/// Pure, so the table can be read and tested.
package struct TabProgram: Equatable, Sendable {
    package enum Glyph: Equatable, Sendable {
        case symbol(String)
        case letters(String)
    }

    /// Never orange or red: those are what a tab wants of you.
    package enum Tint: CaseIterable, Sendable {
        case green, cyan, blue, purple, pink, gray

        /// Darker on a light tile, where the dark theme's would wash out.
        package func color(dark: Bool) -> Color {
            switch self {
            case .green: dark ? Color(red: 0.42, green: 0.80, blue: 0.50) : Color(red: 0.10, green: 0.45, blue: 0.20)
            case .cyan: dark ? Color(red: 0.36, green: 0.80, blue: 0.87) : Color(red: 0.00, green: 0.42, blue: 0.50)
            case .blue: dark ? Color(red: 0.50, green: 0.68, blue: 1.00) : Color(red: 0.12, green: 0.34, blue: 0.78)
            case .purple: dark ? Color(red: 0.76, green: 0.62, blue: 0.98) : Color(red: 0.43, green: 0.24, blue: 0.74)
            case .pink: dark ? Color(red: 0.96, green: 0.56, blue: 0.76) : Color(red: 0.68, green: 0.15, blue: 0.42)
            case .gray: dark ? Color(red: 0.72, green: 0.72, blue: 0.75) : Color(red: 0.36, green: 0.36, blue: 0.40)
            }
        }
    }

    package let name: String
    package let glyph: Glyph
    package let tint: Tint

    package init(name: String, glyph: Glyph, tint: Tint) {
        self.name = name
        self.glyph = glyph
        self.tint = tint
    }

    package static let tests = TabProgram(name: "Tests", glyph: .symbol("testtube.2"), tint: .pink)

    /// The first program of `command` the table knows, behind `sudo`, `env`
    /// and the like; nil for one it doesn't.
    package static func of(command: String) -> TabProgram? {
        for command in ShellCommandLine.commands(in: command) {
            if let found = of(tool: command.tool, arguments: command.arguments) { return found }
        }
        return nil
    }

    private static func of(tool: String, arguments: [String]) -> TabProgram? {
        if testTools.contains(tool) { return tests }
        // `python3.12`, `pip3`.
        let base = tool.hasPrefix("python") || tool.hasPrefix("pip") ? String(tool.prefix { $0.isLetter }) : tool
        guard let known = byTool[base] else { return nil }
        return runners.contains(base) && runsTests(arguments) ? tests : known
    }

    /// `npm test`, `cargo test`, `npm run test:unit`, `python -m pytest`,
    /// `npx vitest`.
    private static func runsTests(_ arguments: [String]) -> Bool {
        var words = arguments.filter { !$0.hasPrefix("-") && !$0.hasPrefix("+") }
        if let first = words.first, ["run", "exec", "x", "dlx"].contains(first) { words.removeFirst() }
        guard let verb = words.first else { return false }
        return verb == "test" || verb == "tests" || verb == "nextest" || verb.hasPrefix("test:") || testTools.contains(verb)
    }

    private static let testTools: Set<String> = [
        "pytest", "jest", "vitest", "rspec", "phpunit", "ctest", "playwright", "cypress", "mocha", "ava", "tox", "nox", "bats", "gotestsum",
    ]

    /// Tools whose own word or script may be a test run.
    private static let runners: Set<String> = [
        "node", "npm", "npx", "pnpm", "yarn", "bun", "bunx", "deno", "python", "uv", "poetry", "go", "cargo", "make", "just", "swift", "gradle",
        "gradlew", "mvn", "mvnw", "dotnet", "rake", "rails", "bundle", "mix", "bazel", "zig",
    ]

    private static let byTool: [String: TabProgram] = {
        var table: [String: TabProgram] = [:]
        func add(_ name: String, _ glyph: Glyph, _ tint: Tint, _ tools: String...) {
            for tool in tools { table[tool] = TabProgram(name: name, glyph: glyph, tint: tint) }
        }
        add("Vim", .symbol("pencil.line"), .green, "vim", "nvim", "vi", "view", "vimdiff")
        add("Editor", .symbol("pencil.line"), .blue, "nano", "emacs", "hx", "helix", "micro", "kak", "pico")
        add("Node", .letters("Js"), .green, "node", "npm", "npx", "pnpm", "yarn", "tsx", "ts-node", "vite", "next")
        add("Bun", .letters("Bn"), .pink, "bun", "bunx")
        add("Deno", .letters("De"), .gray, "deno")
        add("Python", .letters("Py"), .blue, "python", "ipython", "pip", "uv", "poetry", "jupyter", "uvicorn", "gunicorn", "flask")
        add("Go", .letters("Go"), .cyan, "go", "air", "dlv")
        add("Rust", .letters("Rs"), .purple, "cargo", "rustc", "bacon")
        add("Ruby", .letters("Rb"), .pink, "ruby", "irb", "rails", "bundle", "rake")
        add("Java", .letters("Jv"), .blue, "java", "gradle", "gradlew", "mvn", "mvnw", "kotlin", "sbt")
        add("Swift", .letters("Sw"), .purple, "swift", "swiftc", "xcodebuild")
        add("PHP", .letters("Ph"), .purple, "php", "composer", "artisan")
        add("Elixir", .letters("Ex"), .purple, "mix", "iex", "elixir")
        add(".NET", .letters("Nt"), .purple, "dotnet")
        add("Zig", .letters("Zg"), .gray, "zig")
        add("Build", .symbol("hammer"), .gray, "make", "gmake", "cmake", "ninja", "just", "bazel", "task")
        add(
            "Database", .symbol("cylinder.split.1x2"), .cyan, "psql", "pgcli", "mysql", "mycli", "mariadb", "sqlite3", "duckdb", "redis-cli",
            "mongosh", "clickhouse-client", "sqlplus")
        add("Remote", .symbol("globe"), .blue, "ssh", "mosh", "sftp")
        add("Monitor", .symbol("waveform.path.ecg"), .green, "htop", "top", "btop", "btm", "glances", "nvtop", "iotop")
        add("Git", .symbol("arrow.triangle.branch"), .purple, "git", "lazygit", "tig", "gitui", "gh")
        add("Docker", .symbol("shippingbox"), .blue, "docker", "docker-compose", "podman", "lazydocker")
        add("Kubernetes", .symbol("helm"), .blue, "kubectl", "k9s", "helm", "stern")
        add("Terraform", .symbol("square.stack.3d.up"), .purple, "terraform", "tofu", "terragrunt")
        add("Pager", .symbol("doc.text"), .gray, "less", "more", "man", "tail", "bat", "journalctl")
        add("Download", .symbol("arrow.down.circle"), .cyan, "curl", "wget", "rsync", "aria2c")
        add("Multiplexer", .symbol("rectangle.split.3x1"), .gray, "tmux", "screen", "zellij")
        return table
    }()

    /// Every program the table can name, for the tests.
    package static var all: [TabProgram] { byTool.values + [tests] }
}
