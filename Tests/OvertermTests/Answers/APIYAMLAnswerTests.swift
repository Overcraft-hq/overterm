import XCTest

@testable import OvertermAPI
@testable import OvertermCore

/// YAML read into what JSONSerialization would give for the same data
/// (`YAMLReader`), and an OpenAPI document in YAML made into requests, for
/// the Rust side (`SharedAnswers`, docs/rust-answers.md). A double is said
/// as `{"double": …}`, so it isn't taken for a whole number.
final class APIYAMLAnswerTests: XCTestCase {
    static let texts: [String] = [
        "openapi: 3.0.0\ninfo:\n  title: Pets\n  version: '1.0'\npaths:\n  /pets:\n    get:\n      summary: List\n",
        "a: 1\nb: -2\nc: +3\nd: 0x1F\ne: 0o17\nf: 1.5\ng: .5\nh: 1e3\ni: .inf\nj: -.Inf\nk: .nan\nl: 99999999999999999999\nm: 007\n",
        "t: true\nT: True\nU: TRUE\nf: false\ny: yes\non: on\nn: null\nN: ~\nnone:\ne: ''\nq: \"quoted \\\"x\\\" \\n \\u00e9 \\t\"\ns: 'it''s'\n",
        "list:\n  - one\n  - 2\n  - [a, b: c, 3]\n  - {x: 1, y: [true]}\n  -\n  - - nested\n",
        "base: &base\n  name: base\n  port: 80\nchild:\n  <<: *base\n  port: 81\nalias: *base\nscalar: &s hello\ncopy: *s\nmissing: *nowhere\n",
        "literal: |\n  line one\n    indented\n  line three\nkeep: |+\n  kept\n\nstrip: |-\n  stripped\nfolded: >\n  folded\n  together\n\n  apart\n",
        "plain: this is\n  a folded plain\n  scalar\nurl: http://x.test:80/a?b=c#d\ncolon: a: b\n",
        "? complex\n: value\n1: int key\n1.5: float key\ntrue: bool key\nnull: null key\n[a]: seq key\n",
        "tagged: !!str 123\ncustom: !thing {a: 1}\nbinary: !!binary aGk=\n",
        "---\nfirst: 1\n---\nsecond: 2\n...\n---\n",
        "# only a comment\n", "", "- just\n- a list\n", "scalar", "key: [unclosed", "a: b\n c: d\n", "dup: 1\ndup: 2\n",
        "\"quoted key\": 1\n'single': 2\nempty_map: {}\nempty_list: []\n", "a:\n  - b\n  -   c: 1\n      d: 2\n",
    ]

    static func plain(_ value: Any?) -> Any {
        switch value {
        case nil, is NSNull: NSNull()
        case let flag as Bool: flag
        case let number as Int: number
        case let number as Double: ["double": "\(number)"]
        case let text as String: text
        case let list as [Any]: list.map(plain)
        case let map as [String: Any]: map.mapValues(plain)
        default: "\(value!)"
        }
    }

    func testYAMLRead() {
        SharedAnswers.check(
            "api", "yaml",
            Self.texts.map { text in
                SharedAnswers.Case(
                    ["text": text],
                    [
                        "parse": YAMLReader.parse(text).map(Self.plain) ?? "nil",
                        "documents": YAMLReader.documents(text).map { $0.map(Self.plain) } ?? "nil",
                    ])
            })
    }

    func testAnOpenAPIDocumentInYAML() throws {
        let text = """
            openapi: 3.0.3
            info:
              title: Pet Store
            servers:
              - url: https://pets.test/v1
            components:
              securitySchemes:
                key: {type: apiKey, in: header, name: X-Key}
              schemas:
                Pet: &pet
                  type: object
                  properties:
                    name: {type: string, example: Rex}
                    age: {type: integer}
                    weight: {type: number, example: 4.5}
            security: [{key: []}]
            paths:
              /pets/{id}:
                get:
                  tags: [pets]
                  parameters:
                    - {name: id, in: path, required: true, schema: {type: integer, example: 7}}
                    - {name: verbose, in: query, required: true, schema: {type: boolean, default: false}}
                  responses:
                    '200': {description: ok}
                post:
                  tags: [pets]
                  requestBody:
                    content:
                      application/json:
                        schema: *pet

            """
        let document = try XCTUnwrap(APIImport.parseDocument(Data(text.utf8)))
        let imported = try OpenAPIImporter.make(document)
        SharedAnswers.check(
            "api", "yaml-openapi",
            [
                SharedAnswers.Case(
                    ["text": text],
                    [
                        "name": imported.name, "requests": imported.root.allRequests.map(\.file.text), "collection": imported.collectionFile?.text ?? NSNull(),
                        "environments": imported.environments.map { [$0.name, $0.file.text] }, "notes": imported.notes,
                    ])
            ])
    }
}
