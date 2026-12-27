import XCTest

@testable import Overterm
@testable import OvertermShell

/// Every setting as `SettingsSchema` declares it, what each says of a value
/// that doesn't fit, and how a value is read from and written to the file,
/// for the Rust side (`SharedAnswers`, docs/rust-answers.md): both apps read
/// one settings.json, so they must know the same keys, defaults and rules.
final class SettingsSchemaAnswerTests: XCTestCase {
    override func setUp() {
        super.setUp()
        OvertermFeatures.install()
    }

    func testEverySetting() {
        SharedAnswers.check("settings", "schema", SettingsSchema.all.map { SharedAnswers.Case(["key": $0.key], Self.json($0)) })
    }

    /// What each setting says of values of every shape: nil when it takes one.
    func testWhatEachSettingSaysOfAValue() {
        let probes: [(String, SettingValue)] = [
            ("true", .bool(true)), ("3", .int(3)), ("-1", .int(-1)), ("0.5", .double(0.5)), ("\"current\"", .string("current")),
            ("\"\"", .string("")), ("[\"files\"]", .list(["files"])), ("[]", .list([])),
            ("{\"prod\":{\"class\":\"production\"}}", .entries(["prod": ["class": .string("production")]])),
        ]
        var cases: [SharedAnswers.Case] = []
        for spec in SettingsSchema.all {
            var answer: [String: Any] = [:]
            for (name, value) in probes { answer[name] = spec.problem(with: value) ?? NSNull() }
            if let value = spec.defaultValue { answer["default"] = spec.problem(with: value) ?? NSNull() }
            cases.append(SharedAnswers.Case(["key": spec.key], answer))
        }
        SharedAnswers.check("settings", "problems", cases)
    }

    /// A value as the file holds it, read (`SettingValue(json:)`) and written
    /// back (`json`, `members`).
    func testAValueReadAndWritten() {
        let texts = [
            "true", "false", "0", "42", "-7", "1.5", "1e3", "1e20", "0.1", "\"text\"", "\"q\\\"uote é \\n\"", "[]", "[\"a\", \"b\"]",
            "[\"a\", 1]", "[{\"title\": \"CPU\", \"query\": \"rate(x[5m])\", \"n\": 2, \"on\": true}]", "[{\"a\": [1]}]",
            "{\"prod\": {\"class\": \"production\", \"writable\": false, \"charts\": [{\"title\": \"t\"}]}, \"dev\": {}}", "{\"x\": 1}", "null",
        ]
        Answers.check(
            texts.map { text in
                guard let raw = try? JSONSerialization.jsonObject(with: Data(text.utf8), options: .fragmentsAllowed), let value = SettingValue(json: raw)
                else { return SharedAnswers.Case(["json": text], NSNull()) }
                return SharedAnswers.Case(
                    ["json": text],
                    [
                        "kind": Self.shape(value), "written": value.json,
                        "members": value.members.map { $0.map { [$0.name, $0.json] } } ?? NSNull(),
                    ])
            })
    }

    private enum Answers {
        static func check(_ cases: [SharedAnswers.Case]) { SharedAnswers.check("settings", "values", cases) }
    }

    static func shape(_ value: SettingValue) -> String {
        switch value {
        case .bool: "bool"
        case .int: "int"
        case .double: "double"
        case .string: "string"
        case .list: "list"
        case .entries: "entries"
        case .records: "records"
        }
    }

    static func json(_ spec: SettingSpec) -> [String: Any] {
        var out: [String: Any] = [
            "section": spec.section.rawValue, "group": spec.group, "title": spec.title, "kind": kind(spec.kind, key: spec.key),
            "default": spec.defaultValue?.json ?? NSNull(), "held": spec.heldWhenEditedOutside,
        ]
        if let help = spec.help { out["help"] = help }
        if let ghostty = spec.ghostty { out["ghostty"] = ghostty }
        if let requires = spec.requires { out["requires"] = requires }
        if let command = spec.helpCommand { out["helpCommand"] = ["title": command.title, "id": command.id] }
        if let allowed = spec.allowedItems { out["allowedItems"] = allowed }
        return out
    }

    static func options(_ options: [SettingOption]) -> [[String: Any]] {
        options.map { option in
            var out: [String: Any] = ["value": option.value, "label": option.label]
            if let toggle = option.toggle { out["toggle"] = toggle }
            return out
        }
    }

    static func field(_ field: SettingField) -> [String: Any] {
        var out: [String: Any] = ["name": field.name, "kind": kind(field.kind, key: nil), "required": field.required]
        if let help = field.help { out["help"] = help }
        return out
    }

    static func kind(_ kind: SettingKind, key: String?) -> [String: Any] {
        switch kind {
        case .toggle: return ["type": "toggle"]
        case .choice(let choices): return ["type": "choice", "options": options(choices)]
        case .dynamicChoice(let source):
            return ["type": "dynamicChoice", "source": source == .themes ? "themes" : "monospacedFonts"]
        case .integer(let range, let step, let unit):
            return ["type": "integer", "min": range.lowerBound, "max": range.upperBound, "step": step, "unit": unit]
        case .number(let range, let step): return ["type": "number", "min": range.lowerBound, "max": range.upperBound, "step": step]
        case .text(let placeholder, let monospaced): return ["type": "text", "placeholder": placeholder, "monospaced": monospaced]
        case .color: return ["type": "color"]
        case .shortcut: return ["type": "shortcut"]
        case .file(let types): return ["type": "file", "types": types]
        case .lines(let placeholder): return ["type": "lines", "placeholder": placeholder]
        case .order(let choices): return ["type": "order", "options": options(choices)]
        case .list(let placeholder): return ["type": "list", "placeholder": placeholder]
        case .entries(let entries): return ["type": "entries", "noun": entries.noun, "fields": entries.fields.map(field)]
        case .records(let fields): return ["type": "records", "fields": fields.map(field)]
        }
    }
}

/// A key as keybindings.json writes it (`KeyCombo`), for the Rust side.
final class KeyComboAnswerTests: XCTestCase {
    func testAKeyReadAndWritten() {
        let texts = [
            "cmd+shift+d", "CMD+Shift+D", "  ctrl+alt+left ", "cmd+=", "cmd++", "cmd+shift++", "+", "alt+space", "super+k", "opt+option+x",
            "control+f5", "f12", "cmd+f13", "cmd+", "", "cmd+shift", "hyper+k", "cmd+enter", "cmd+pageup", "ctrl+`", "cmd+\\", "cmd+ö", "cmd+ab",
            "shift+tab", "cmd+escape", "cmd+c", "cmd+space", "alt+cmd+c",
        ]
        SharedAnswers.check(
            "settings", "key-combo",
            texts.map { text in
                guard let combo = KeyCombo(text) else { return SharedAnswers.Case(["text": text], NSNull()) }
                return SharedAnswers.Case(
                    ["text": text],
                    [
                        "text": combo.text, "display": combo.display, "ghostty": combo.ghostty, "hasKeyCode": combo.virtualKeyCode != nil,
                        "refusedAsHotKey": ClipboardOptions.refusesHotKey(combo),
                    ])
            })
    }
}
