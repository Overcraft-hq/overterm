import XCTest

@testable import Overterm
@testable import OvertermAPI
@testable import OvertermCore

/// API-U13: a flat input schema as a form over the arguments' JSON, and the
/// arguments checked before Call.
final class MCPArgumentFormTests: XCTestCase {
    private func schema(_ json: String) -> JSONValue {
        (try? JSONDecoder().decode(JSONValue.self, from: Data(json.utf8))) ?? .null
    }

    private let flat = """
        {"type": "object", "required": ["query"], "properties": {
          "query": {"type": "string", "description": "What to look for"},
          "limit": {"type": "integer"},
          "ratio": {"type": ["number", "null"]},
          "exact": {"type": "boolean"},
          "order": {"type": "string", "enum": ["asc", "desc"]}
        }}
        """

    func testAFlatSchemaIsAFormRequiredFirst() throws {
        let form = try XCTUnwrap(MCPArgumentForm.make(schema(flat)))
        XCTAssertEqual(form.fields.map(\.name), ["query", "exact", "limit", "order", "ratio"])
        XCTAssertEqual(form.fields.first?.required, true)
        XCTAssertEqual(form.fields.first?.description, "What to look for")
        XCTAssertEqual(form.fields.map(\.kind), [.string, .boolean, .integer, .choice(["asc", "desc"]), .number])
        XCTAssertEqual(MCPArgumentForm.make(schema(#"{"type": "object"}"#))?.fields, [], "no arguments is a form of none")
    }

    func testAnythingDeeperKeepsTheJSONEditor() {
        XCTAssertNil(MCPArgumentForm.make(schema(#"{"type":"object","properties":{"tags":{"type":"array","items":{"type":"string"}}}}"#)))
        XCTAssertNil(MCPArgumentForm.make(schema(#"{"type":"object","properties":{"where":{"type":"object"}}}"#)))
        XCTAssertNil(MCPArgumentForm.make(schema(#"{"type":"object","properties":{"id":{"anyOf":[{"type":"string"},{"type":"integer"}]}}}"#)))
        XCTAssertNil(MCPArgumentForm.make(schema(#"{"type":"object","properties":{"n":{"enum":[1,2]}}}"#)))
        XCTAssertNil(MCPArgumentForm.make(.null))
        XCTAssertNil(
            MCPArgumentForm.make(schema(#"{"type":"object","properties":{"value":{"type":["string","integer"]}}}"#)), "a type of several")
    }

    /// A property whose type is several: any of them is let through, the
    /// server judging which.
    func testAPropertyOfSeveralTypesTakesAnyOfThem() {
        let s = schema(#"{"type":"object","properties":{"value":{"type":["string","integer"]},"n":{"type":["integer","null"]}}}"#)
        XCTAssertEqual(MCPArgumentForm.problems(in: #"{"value": 7}"#, schema: s), [])
        XCTAssertEqual(MCPArgumentForm.problems(in: #"{"value": "seven"}"#, schema: s), [])
        XCTAssertEqual(MCPArgumentForm.problems(in: #"{"n": "x"}"#, schema: s), ["“n” must be a whole number."], "one type besides null is still checked")
        XCTAssertEqual(
            MCPArgumentForm.problems(in: #"{"value": true}"#, schema: s), ["“value” must be text or a whole number."], "a value none of them takes")
        XCTAssertEqual(MCPArgumentForm.problems(in: #"{"value": null}"#, schema: s), ["“value” must be text or a whole number."], "null isn't listed")
        let open = schema(#"{"type":"object","properties":{"value":{"type":["string","object"]}}}"#)
        XCTAssertEqual(MCPArgumentForm.problems(in: #"{"value": {"a": 1}}"#, schema: open), [], "an object, listed")
        XCTAssertEqual(MCPArgumentForm.problems(in: #"{"value": true}"#, schema: open), ["“value” must be text or an object."], "an object among them is checked too")
    }

    /// The form edits the JSON text: numbers as numbers, an optional field
    /// emptied taken out, what isn't a number kept for the check to name.
    func testAFieldTypedChangesTheArgumentsText() throws {
        let form = try XCTUnwrap(MCPArgumentForm.make(schema(flat)))
        func field(_ name: String) -> MCPArgumentForm.Field { form.fields.first { $0.name == name }! }
        var text = #"{"query": "", "limit": 0}"#
        text = MCPArgumentForm.setting(field("query"), to: "cats", in: text)
        text = MCPArgumentForm.setting(field("limit"), to: "10", in: text)
        text = MCPArgumentForm.setting(field("ratio"), to: "0.5", in: text)
        text = MCPArgumentForm.setting(field("exact"), to: "true", in: text)
        let object = MCPArgumentForm.object(of: text)
        XCTAssertEqual(object["query"], .string("cats"))
        XCTAssertEqual(object["limit"], .int(10))
        XCTAssertEqual(object["ratio"], .double(0.5))
        XCTAssertEqual(object["exact"], .bool(true))
        XCTAssertEqual(MCPArgumentForm.display(object["limit"]), "10")
        text = MCPArgumentForm.setting(field("limit"), to: "", in: text)
        XCTAssertNil(MCPArgumentForm.object(of: text)["limit"], "an optional field emptied isn't sent")
        text = MCPArgumentForm.setting(field("limit"), to: "ten", in: text)
        XCTAssertEqual(MCPArgumentForm.object(of: text)["limit"], .string("ten"))
        XCTAssertEqual(MCPArgumentForm.problems(in: text, schema: schema(flat)), ["“limit” must be a whole number."])
    }

    /// A number typed a character at a time keeps its point and its
    /// trailing zeros while they say the value stored.
    func testWhatIsTypedIsKeptWhileItSaysTheStoredValue() throws {
        let form = try XCTUnwrap(MCPArgumentForm.make(schema(flat)))
        let ratio = try XCTUnwrap(form.fields.first { $0.name == "ratio" })
        var text = "{}"
        for typed in ["1", "1.", "1.5", "1.50"] {
            text = MCPArgumentForm.setting(ratio, to: typed, in: text)
            let stored = MCPArgumentForm.object(of: text)["ratio"]
            XCTAssertTrue(MCPArgumentForm.says(typed, stored, as: ratio), "“\(typed)” is kept over \(String(describing: stored))")
        }
        XCTAssertEqual(MCPArgumentForm.object(of: text)["ratio"], .double(1.5), "and the value sent is the number")
        XCTAssertFalse(MCPArgumentForm.says("1.5", .int(2), as: ratio), "changed in the JSON: the stored value shows")
        let query = try XCTUnwrap(form.fields.first { $0.name == "query" })
        XCTAssertTrue(MCPArgumentForm.says("cats", .string("cats"), as: query))
        XCTAssertFalse(MCPArgumentForm.says("cat", .string("cats"), as: query))
    }

    func testTheArgumentsAreCheckedBeforeCall() {
        let s = schema(flat)
        XCTAssertEqual(MCPArgumentForm.problems(in: "{", schema: s), ["The arguments aren't JSON."])
        XCTAssertEqual(MCPArgumentForm.problems(in: "[]", schema: s), ["The arguments must be a JSON object."])
        XCTAssertEqual(MCPArgumentForm.problems(in: "{}", schema: s), ["“query” is required."])
        XCTAssertEqual(MCPArgumentForm.problems(in: #"{"query": ""}"#, schema: s), [], "required is there: an empty string is a value")
        XCTAssertEqual(MCPArgumentForm.problems(in: #"{"query": null}"#, schema: s), ["“query” must be text."], "null, where the type is only text")
        XCTAssertEqual(MCPArgumentForm.problems(in: #"{"query": "a", "ratio": null}"#, schema: s), [], "null, where the type lets it be")
        let nullable = schema(#"{"type":"object","required":["value"],"properties":{"value":{"type":["string","null"]}}}"#)
        XCTAssertEqual(MCPArgumentForm.problems(in: #"{"value": null}"#, schema: nullable), [], "a required one may be null when its type says so")
        XCTAssertEqual(
            MCPArgumentForm.problems(in: #"{"query": 3, "exact": "yes", "order": "up", "ratio": "x"}"#, schema: s),
            ["“exact” must be true or false.", "“order” must be one of asc, desc.", "“query” must be text.", "“ratio” must be a number."])
        XCTAssertEqual(MCPArgumentForm.problems(in: #"{"query": "a", "limit": 3, "ratio": 2, "ratio2": {}}"#, schema: s), [])
        // A deeper schema: only what can be told at the top.
        let deep = schema(#"{"type":"object","required":["filter"],"properties":{"filter":{"type":"object"}}}"#)
        XCTAssertEqual(MCPArgumentForm.problems(in: "{}", schema: deep), ["“filter” is required."])
        XCTAssertEqual(MCPArgumentForm.problems(in: #"{"filter": {"a": 1}}"#, schema: deep), [])
        XCTAssertEqual(MCPArgumentForm.problems(in: "{}", schema: .null), [])
    }
}
