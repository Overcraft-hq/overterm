import XCTest

@testable import Overterm

/// Every command a key can do (`KeyCommands`), two-step keys
/// (`KeySequence`) and keybindings.json as the app reads and writes it
/// (`Keybindings`), for the Rust side (`SharedAnswers`, docs/rust-answers.md).
/// Ghostty's own defaults are given, the same table on both sides.
@MainActor
final class KeybindingsAnswerTests: XCTestCase {
    func testEveryCommand() {
        SharedAnswers.check(
            "settings", "commands",
            KeyCommands.all.map { command in
                SharedAnswers.Case(
                    ["id": command.id],
                    [
                        "title": command.title, "group": command.group, "key": command.defaultKey ?? NSNull(), "ghostty": command.ghostty ?? NSNull(),
                        "menu": command.menu, "editor": command.editor, "browser": command.browser,
                    ])
            })
    }

    func testTwoStepKeys() {
        let texts = ["cmd+j d", "cmd+k cmd+s", "ctrl+x  ctrl+s", "j d", "f5 x", "cmd+j escape", "cmd+j", "cmd+j d e", "", "cmd+j nope", "alt+g shift+tab"]
        SharedAnswers.check(
            "settings", "key-sequence",
            texts.map { text in
                guard let sequence = KeySequence(text) else { return SharedAnswers.Case(["text": text], NSNull()) }
                return SharedAnswers.Case(
                    ["text": text], ["text": sequence.text, "display": sequence.display, "refusal": sequence.refusal.map { $0 as Any } ?? NSNull()] as [String: Any])
            })
    }

    /// Ghostty's defaults for some of its actions, as `GhosttyRuntime` would say.
    static let ghosttyDefaults: [String: String] = [
        "new_tab": "cmd+t", "close_surface": "cmd+w", "open_config": "cmd+,", "quit": "cmd+q", "copy_to_clipboard": "cmd+c",
        "paste_from_clipboard": "cmd+v", "new_split:right": "cmd+d", "new_split:down": "shift+cmd+d", "toggle_fullscreen": "ctrl+cmd+f",
        "increase_font_size:1": "cmd+=", "decrease_font_size:1": "cmd+-", "reset_font_size": "cmd+0", "select_all": "cmd+a",
        "jump_to_prompt:-1": "cmd+up", "jump_to_prompt:1": "cmd+down", "clear_screen": "cmd+k", "next_tab": "ctrl+tab",
    ]

    enum Step {
        case save(String)
        case set(String, String?)
        case reassign(String, String, [String])
        case reset(String)
        case resetAll

        var json: [String: Any] {
            switch self {
            case .save(let text): ["save": text]
            case .set(let id, let key): ["set": id, "key": key ?? NSNull()]
            case .reassign(let id, let key, let from): ["reassign": id, "key": key, "from": from]
            case .reset(let id): ["reset": id]
            case .resetAll: ["resetAll": true]
            }
        }
    }

    static let scenarios: [(String, String?, [Step])] = [
        ("no file", nil, [.set("tabs.new", "alt+cmd+t"), .set("tabs.new", "cmd+t"), .set("app.quit", nil), .reset("app.quit")]),
        (
            "a file by hand", "// mine\n[\n  { \"key\": \"cmd+shift+d\", \"command\": \"tabs.new\" },\n  { \"key\": \"cmd+q\", \"command\": \"-app.quit\" },\n]\n",
            [.set("tasks.new", "cmd+shift+d"), .reassign("tasks.new", "shift+cmd+d", ["tabs.new"]), .resetAll]
        ),
        (
            "problems",
            "[\n  { \"key\": \"cmd+x+y\", \"command\": \"tabs.new\" },\n  { \"key\": \"cmd+t\" },\n  { \"key\": \"cmd+t\", \"command\": \"no.such\" },\n  7,\n  { \"key\": \"cmd+j d\", \"command\": \"tabs.new\" }\n]\n",
            [.save("[ { \"key\": "), .set("tabs.new", "cmd+y"), .save("[\n  { \"key\": \"cmd+j d\", \"command\": \"-tabs.new\" }\n]\n")]
        ),
        (
            "clashes and Ghostty's keys", nil,
            [
                .set("tabs.new", "cmd+w"), .set("tabs.new", "cmd+k"), .save("[\n  { \"key\": \"cmd+f\", \"command\": \"tabs.new\" }\n]\n"),
                .save("[\n  { \"key\": \"cmd+up\", \"command\": \"terminal.clear\" }\n]\n"),
            ]
        ),
    ]

    func testTheFilesAnswers() throws {
        var cases: [SharedAnswers.Case] = []
        for (name, file, steps) in Self.scenarios {
            let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-keys-\(UUID().uuidString)")
            defer { try? FileManager.default.removeItem(at: dir) }
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            let url = dir.appendingPathComponent("keybindings.json")
            if let file { try file.write(to: url, atomically: true, encoding: .utf8) }
            let keys = Keybindings(url: url, ghosttyDefault: { Self.ghosttyDefaults[$0].flatMap(KeyCombo.init) }, watch: false)
            var snapshots: [Any] = [Self.snapshot(keys, url: url)]
            for step in steps {
                switch step {
                case .save(let text): keys.save(text: text)
                case .set(let id, let key): keys.set(KeyCommands.byID[id]!, to: key.flatMap(KeyCombo.init))
                case .reassign(let id, let key, let from): keys.reassign(KeyCommands.byID[id]!, to: KeyCombo(key)!, from: from.compactMap { KeyCommands.byID[$0] })
                case .reset(let id): keys.reset(KeyCommands.byID[id]!)
                case .resetAll: keys.resetAll()
                }
                snapshots.append(Self.snapshot(keys, url: url))
            }
            cases.append(
                SharedAnswers.Case(
                    ["name": name, "file": file ?? NSNull(), "ghosttyDefaults": Self.ghosttyDefaults, "steps": steps.map(\.json)], snapshots))
        }
        SharedAnswers.check("settings", "keybindings", cases)
    }

    static func snapshot(_ keys: Keybindings, url: URL) -> [String: Any] {
        var changed: [String: Any] = [:]
        var conflicts: [String: Any] = [:]
        for command in KeyCommands.all {
            if keys.isChanged(command) { changed[command.id] = keys.key(for: command)?.text ?? NSNull() }
            let clashes = keys.conflicts(for: command).map(\.id)
            if !clashes.isEmpty { conflicts[command.id] = clashes }
        }
        var defaults: [String: Any] = [:]
        for command in KeyCommands.all where command.ghostty != nil { defaults[command.id] = keys.defaultKey(command)?.text ?? NSNull() }
        return [
            "problems": keys.problems, "file": (try? String(contentsOf: url, encoding: .utf8)) ?? NSNull(), "changed": changed, "conflicts": conflicts,
            "defaults": defaults, "ghosttyLines": keys.ghosttyLines, "sequences": keys.allSequences.map { [$0.sequence.text, $0.command] },
        ]
    }
}
