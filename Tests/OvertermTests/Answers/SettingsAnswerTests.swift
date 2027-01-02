import XCTest

@testable import Overterm

/// How settings.json and keybindings.json are read and edited in place
/// (`SettingsJSON`), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): the two apps live side by side on one file, so
/// both read it alike and change only the line that changes.
final class SettingsAnswerTests: XCTestCase {
    static let texts = [
        "",
        "   \n\t\n",
        "// only a comment\n",
        "/* a block */\n",
        "{}",
        "{\n}\n",
        "{\n  \"a\": 1\n}\n",
        "{\n  // mine\n  \"a\": true, // after\n  /* block */ \"b\": \"x\",\n}\n",
        "{\"a\": [1, 2, 3,], \"b\": {\"c\": null,},}",
        "{\n  \"url\": \"http://x//y\", // a comment after a // in a string\n  \"s\": \"a /* not */ b\"\n}\n",
        "{\n  \"esc\": \"q\\\"uote \\\\ \\n \\u00e9\"\n}\n",
        "{\n  \"n\": -1.5e3,\n  \"m\": 0,\n  \"big\": 12345678901234\n}\n",
        "{ unquoted: 1 }",
        "{ 'single': 'quotes' }",
        "{ \"hex\": 0x1F }",
        "{ \"a\": 1 \"b\": 2 }",
        "{ \"a\": ",
        "[]",
        "[\n  { \"key\": \"cmd+k\", \"command\": \"palette.open\" }, // mine\n]\n",
        "\"just a string\"",
        "42",
        "{\n  \"a\": 1\n}\n// trailing comment\n",
        "{\n  \"twice\": 1,\n  \"twice\": 2\n}\n",
    ]

    func testAFileIsReadAsJSON5() {
        SharedAnswers.check(
            "settings", "read",
            Self.texts.map { text in
                var answer: [String: Any] = [:]
                do { answer["object"] = try SettingsJSON.object(from: text) } catch { answer["object"] = ["error": true] }
                do { answer["array"] = try SettingsJSON.array(from: text) } catch { answer["array"] = ["error": true] }
                return SharedAnswers.Case(["text": text], answer)
            })
    }

    struct Edit {
        let text: String
        let key: String
        let json: String?
        var members: [(String, String)]? = nil
    }

    static let edits: [Edit] = [
        Edit(text: "{\n  \"a\": 1\n}\n", key: "a", json: "2"),
        Edit(text: "{\n  \"a\": 1\n}\n", key: "a", json: nil),
        Edit(text: "{\n  \"a\": 1\n}\n", key: "b", json: "\"x\""),
        Edit(text: "{\n  \"a\": 1 // mine\n}\n", key: "b", json: "true"),
        Edit(text: "{\n  \"a\": 1, // mine\n  \"b\": 2\n}\n", key: "a", json: "3"),
        Edit(text: "{\n  \"a\": \"it's \\\"quoted\\\"\", // kept\n}\n", key: "a", json: "\"new\""),
        Edit(text: "{\n}\n", key: "a", json: "1"),
        Edit(text: "{\n  // only a comment\n}\n", key: "a", json: "1"),
        Edit(text: "{\n\t\"a\": 1\n}\n", key: "b", json: "2"),
        Edit(text: "{\n  \"a\": [1, 2], // list\n  \"b\": {\"c\": 1}\n}\n", key: "a", json: "[3]"),
        Edit(text: "{\n  \"a\": [1, 2], // list\n  \"b\": {\"c\": 1}\n}\n", key: "b", json: "{}"),
        Edit(text: "{\n  \"a\": {\n", key: "a", json: "1"),
        Edit(text: "{\"a\": 1}", key: "a", json: "2"),
        Edit(text: "{\"a\": 1}", key: "b", json: "2"),
        Edit(text: "{\n  \"a\": 1\n}\n", key: "missing", json: nil),
        Edit(text: "", key: "a", json: "1"),
        Edit(text: "{\n  \"a\\\"b\": 1\n}\n", key: "a\"b", json: "2"),
        Edit(
            text: "{\n  \"kubernetes.agentWrites\": [\n    \"kind-fake\", // mine\n    // dev's\n    \"fake-dev\"\n  ]\n}\n", key: "kubernetes.agentWrites",
            json: "[]", members: [("fake-dev", "\"fake-dev\""), ("kind-fake", "\"kind-fake\""), ("acme-dev", "\"acme-dev\"")]),
        Edit(
            text: "{\n  \"kubernetes.agentWrites\": [\n    \"kind-fake\", // mine\n    // dev's\n    \"fake-dev\"\n  ]\n}\n", key: "kubernetes.agentWrites",
            json: "[\"x\"]"),
        Edit(
            text: "{\n  \"kubernetes.agentWrites\": [\n    \"kind-fake\" // mine\n  ],\n  \"b\": 1\n}\n", key: "kubernetes.agentWrites", json: nil),
        Edit(
            text:
                "{\n  \"kubernetes.contexts\": { // the clusters\n    // prod\n    \"prod\": { \"class\": \"production\" },\n    \"dev\": {\n      \"class\": \"local\" // inside\n    }\n    // closing\n  }\n}\n",
            key: "kubernetes.contexts", json: "{}",
            members: [("dev", "\"dev\": {\"class\":\"remote\"}"), ("stage", "\"stage\": {\"class\":\"remote\"}")]),
        Edit(text: "{\n  \"x\": [\n    /* block\n       over lines */ \"a\"\n  ]\n}\n", key: "x", json: "[]", members: [("a", "\"a\"")]),
        Edit(text: "{\n  \"x\": [\n  ]\n}\n", key: "x", json: "[]", members: []),
        Edit(text: "{\n  \"a\": 1\n}", key: "b", json: "2"),
        Edit(text: "{\n  \"aa\": 1,\n  \"a\": 2\n}\n", key: "a", json: "3"),
    ]

    func testAValueIsChangedOnItsLine() {
        SharedAnswers.check(
            "settings", "edit-in-place",
            Self.edits.map { edit in
                var input: [String: Any] = ["text": edit.text, "key": edit.key, "json": edit.json ?? NSNull()]
                if let members = edit.members { input["members"] = members.map { [$0.0, $0.1] } }
                let result = SettingsJSON.setting(edit.text, key: edit.key, json: edit.json, members: edit.members?.map { (name: $0.0, json: $0.1) })
                return SharedAnswers.Case(input, result ?? NSNull())
            })
    }
}
