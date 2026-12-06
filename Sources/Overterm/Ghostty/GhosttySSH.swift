import Foundation

/// Ghostty's `shell-integration-features`, as the bits `ghostty_config_get`
/// hands back: its packed struct's fields in declaration order (Ghostty
/// v1.4.0, `src/config/Config.zig`, `ShellIntegrationFeatures`).
///
/// A `shell-integration-features` line resets every feature it doesn't name
/// to Ghostty's default, so Settings can't write only the two ssh features:
/// a later line would undo the user's own `no-cursor` or `sudo`. It writes
/// all six, the others as the user's Ghostty config has them.
package struct ShellIntegrationFeatures: OptionSet, Sendable, Equatable {
    package let rawValue: UInt32
    package init(rawValue: UInt32) { self.rawValue = rawValue }

    package static let cursor = Self(rawValue: 1 << 0)
    package static let sudo = Self(rawValue: 1 << 1)
    package static let title = Self(rawValue: 1 << 2)
    /// TERM falls back to xterm-256color over ssh; COLORTERM, TERM_PROGRAM
    /// and TERM_PROGRAM_VERSION are sent (if the host's sshd accepts them).
    package static let sshEnv = Self(rawValue: 1 << 3)
    /// xterm-ghostty's terminfo installed on the host with `tic` at the
    /// first connection, cached in `$XDG_STATE_HOME/ghostty/ssh_cache`.
    package static let sshTerminfo = Self(rawValue: 1 << 4)
    package static let path = Self(rawValue: 1 << 5)

    /// Ghostty's own defaults: both ssh features off.
    package static let ghosttyDefaults: Self = [.cursor, .title, .path]

    /// Every feature with its name, in the order the line lists them.
    package static let named: [(Self, String)] = [
        (.cursor, "cursor"), (.sudo, "sudo"), (.title, "title"), (.sshEnv, "ssh-env"), (.sshTerminfo, "ssh-terminfo"), (.path, "path"),
    ]

    /// The setting keys (Settings ▸ Terminal ▸ SSH).
    package static let sshEnvKey = "terminal.sshEnv"
    package static let sshTerminfoKey = "terminal.sshTerminfo"

    /// The Ghostty line for what Settings sets of the two ssh features,
    /// over `base` (the user's Ghostty config without Settings' overrides,
    /// Ghostty's defaults when it can't be read); nil when neither is set.
    package static func line(base: Self?, sshEnv: Bool?, sshTerminfo: Bool?) -> String? {
        guard sshEnv != nil || sshTerminfo != nil else { return nil }
        var features = base ?? ghosttyDefaults
        if let sshEnv { if sshEnv { features.insert(.sshEnv) } else { features.remove(.sshEnv) } }
        if let sshTerminfo { if sshTerminfo { features.insert(.sshTerminfo) } else { features.remove(.sshTerminfo) } }
        let parts = named.map { feature, name in features.contains(feature) ? name : "no-" + name }
        return "shell-integration-features = " + parts.joined(separator: ",")
    }
}

/// Ghostty's shell integration wraps `ssh` in a function that runs
/// `"$GHOSTTY_BIN_DIR/ghostty" +ssh …` when an ssh feature is on, and
/// libghostty sets `GHOSTTY_BIN_DIR` to the directory of the executable it
/// runs in — Overterm.app/Contents/MacOS, where there was no `ghostty`:
/// with `ssh-env` or `ssh-terminfo` in the user's Ghostty config, `ssh` in
/// a pane failed with "no such file or directory". The bundle has a
/// `ghostty` link to Overterm's own executable there (Scripts/make-app.sh),
/// and this decides, before the app starts, whether a launch is that CLI.
///
/// Only Ghostty's `+ssh` and `+ssh-cache` actions run: the rest of
/// Ghostty's CLI (`+edit-config`, `+new-window`…) is about Ghostty.app.
/// The action is found as libghostty finds it (`src/cli/action.zig`,
/// `detectIter` with `detectSpecialCase`), since libghostty is what runs it.
package enum GhosttyCLI {
    package static let allowed: Set<String> = ["ssh", "ssh-cache"]

    package enum Decision: Equatable {
        /// Start the app.
        case app
        /// Run libghostty's CLI action (`ghostty_cli_try_action`), then exit.
        case run(String)
        /// Started as `ghostty` with nothing it may run: say so, exit 64.
        case refuse(String)
    }

    package static func decide(arguments: [String]) -> Decision {
        let shim = (arguments.first.map { ($0 as NSString).lastPathComponent }) == "ghostty"
        switch action(in: Array(arguments.dropFirst())) {
        case .some(.success(let name)) where allowed.contains(name):
            return .run(name)
        case .some(.success(let name)):
            return shim ? .refuse("Overterm's ghostty runs only +ssh and +ssh-cache, not +\(name).") : .app
        case .some(.failure(let problem)):
            return shim ? .refuse(problem.text) : .app
        case nil:
            return shim ? .refuse("Overterm's ghostty runs only +ssh and +ssh-cache (Ghostty's shell integration calls it).") : .app
        }
    }

    private struct Problem: Error {
        let text: String
    }

    /// libghostty's choice of action: the first `+name`; `-e` ends the search
    /// before one; `--version` is the version action wherever it stands;
    /// `--help`/`-h` is help unless an action is named.
    private static func action(in arguments: [String]) -> Result<String, Problem>? {
        var pending: String?
        var fallback: String?
        for argument in arguments {
            if argument == "-e", pending == nil { return nil }
            if argument == "--version" { return .success("version") }
            if argument == "--help" || argument == "-h" { fallback = "help" }
            guard argument.hasPrefix("+") else { continue }
            if pending != nil { return .failure(Problem(text: "More than one action was given (an argument starting with +).")) }
            pending = String(argument.dropFirst())
        }
        return (pending ?? fallback).map { .success($0) }
    }
}

extension GhosttyCLI.Decision {
    package var refusal: String? {
        if case .refuse(let text) = self { return text }
        return nil
    }
}
