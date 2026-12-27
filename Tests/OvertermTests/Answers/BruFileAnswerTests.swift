import XCTest

@testable import OvertermCore

/// Bruno's files (`BruFile`, `BruBlock`, `BruPair`) read, written back and
/// edited, for the Rust side (`SharedAnswers`, docs/rust-answers.md): the
/// same file opens in Bruno, `bru run`, the Swift app and the Rust one, and
/// an edit changes only the block it is in.
final class BruFileAnswerTests: XCTestCase {
    static let files: [String] = [
        BruFileTests.request,
        BruFileTests.request.replacingOccurrences(of: "\n", with: "\r\n"),
        "meta {\n    name:   Odd  \n  seq: 1\n}\n\n\n# kept\nget {\n  url: http://x\n}",
        "",
        "\n\n",
        "get {\n  url: http://x\n",
        "body:grpc {\n  name: first\n  content: '''\n    {\"a\": 1}\n  '''\n}\n\nbody:grpc {\n  name: second\n  content: '''\n    {}\n  '''\n}\n",
        "headers {\n  \"a: b\": 1\n  \"q\\\"uote\": 2\n  ~\"~x\": 3\n  bad line\n  : empty key\n}\n",
        "tags [\n  a, b,\n  c\n]\n",
        "docs {\n  line one\n\n    indented more\n  }\n}\n",
        "example {\n  name: ok\n  request: {\n    url: x\n  }\n}\n\nexample {\n  name: two\n}\n",
        "vars:secret [\n  token\n]\n\nvars {\n  host: http://h\n  multi: '''\n    a\n    b\n  '''\n}\n",
        "get{\n  url: x\n}\n",
        " get {\n  url: x\n}\n",
        "meta {\n  name: Ünïcode 🙂\n}\n",
    ]

    enum Op {
        case setValue(String, String, String)
        case removeValue(String, String)
        case setText(String, String?)
        case setList(String, [String])
        case setPairs(String, [(String, String, Bool)], Bool)
        case rename(String, String)
        case remove(String)
        case setBlocks(String, [[(String, String)]])
        case append(String, [(String, String)])

        var json: [String: Any] {
            switch self {
            case .setValue(let name, let key, let value): ["op": "setValue", "name": name, "key": key, "value": value]
            case .removeValue(let name, let key): ["op": "removeValue", "name": name, "key": key]
            case .setText(let name, let text): ["op": "setText", "name": name, "text": text ?? NSNull()]
            case .setList(let name, let items): ["op": "setList", "name": name, "items": items]
            case .setPairs(let name, let pairs, let keepEmpty):
                ["op": "setPairs", "name": name, "pairs": pairs.map { [$0.0, $0.1, $0.2] as [Any] }, "keepEmpty": keepEmpty]
            case .rename(let old, let new): ["op": "rename", "name": old, "to": new]
            case .remove(let name): ["op": "remove", "name": name]
            case .setBlocks(let name, let blocks): ["op": "setBlocks", "name": name, "blocks": blocks.map { $0.map { [$0.0, $0.1] } }]
            case .append(let name, let pairs): ["op": "append", "name": name, "pairs": pairs.map { [$0.0, $0.1] }]
            }
        }

        func apply(_ file: inout BruFile) {
            switch self {
            case .setValue(let name, let key, let value): file.setValue(value, for: key, in: name)
            case .removeValue(let name, let key): file.removeValue(key, in: name)
            case .setText(let name, let text): file.setText(name, text)
            case .setList(let name, let items): file.setList(name, items)
            case .setPairs(let name, let pairs, let keepEmpty):
                file.setPairs(name, pairs.map { BruPair(key: $0.0, value: $0.1, enabled: $0.2) }, keepEmpty: keepEmpty)
            case .rename(let old, let new): file.rename(old, to: new)
            case .remove(let name): file.remove(name)
            case .setBlocks(let name, let blocks): file.setBlocks(name, blocks.map { $0.map { BruPair(key: $0.0, value: $0.1) } })
            case .append(let name, let pairs): file.append(BruBlock(name: name, content: .dictionary(pairs.map { BruPair(key: $0.0, value: $0.1) })))
            }
        }
    }

    static let edits: [(Int, [Op])] = [
        (0, [.setValue("post", "url", "http://y")]), (0, [.setValue("headers", "x-new", "v")]), (0, [.setValue("params:query", "page", "3")]),
        (0, [.removeValue("headers", "x-request-id")]), (0, [.setText("docs", nil)]), (0, [.setText("body:json", "{\n  \"a\": 1\n}")]),
        (0, [.rename("post", "put")]), (0, [.remove("meta")]), (0, [.remove("tests"), .remove("docs")]), (0, [.setText("script:post-response", "x()")]),
        (0, [.setList("vars:secret", ["token", "key"])]), (0, [.setPairs("headers", [], false)]), (0, [.setPairs("auth:basic", [("username", "a", true), ("password", "", false)], false)]),
        (1, [.setValue("post", "url", "http://x"), .setText("docs", nil), .setPairs("headers", [("a", "1", true)], false)]), (2, [.setValue("get", "url", "http://y")]),
        (2, [.setValue("meta", "seq", "2")]), (3, [.setValue("get", "url", "http://new")]), (3, [.setText("docs", "hello")]),
        (6, [.setBlocks("body:grpc", [[("name", "first"), ("content", "{\"a\": 1}")], [("name", "third"), ("content", "x")]])]), (6, [.setBlocks("body:grpc", [])]),
        (7, [.setValue("headers", "a: b", "9")]), (8, [.setList("tags", [])]), (10, [.append("example", [("name", "three")])]), (11, [.setValue("vars", "multi", "x\ny")]),
        (14, [.setValue("meta", "name", "Ğüşiöç")]), (4, [.setText("body:text", "t"), .setValue("post", "url", "u")]),
    ]

    func testFilesReadAndWrittenBack() {
        SharedAnswers.check(
            "api", "bru-read",
            Self.files.map { text in
                let file = BruFile(parsing: text)
                return SharedAnswers.Case(["text": text], ["text": file.text, "lineEnding": file.lineEnding, "segments": file.segments.map(Self.json)])
            })
    }

    func testFilesEdited() {
        SharedAnswers.check(
            "api", "bru-edit",
            Self.edits.map { index, ops in
                var file = BruFile(parsing: Self.files[index])
                for op in ops { op.apply(&file) }
                return SharedAnswers.Case(["text": Self.files[index], "ops": ops.map(\.json)], ["text": file.text, "segments": file.segments.map(Self.json)])
            })
    }

    static func json(_ segment: BruFile.Segment) -> [String: Any] {
        switch segment {
        case .gap(let text): return ["gap": text]
        case .block(let block):
            let content: Any =
                switch block.content {
                case .dictionary(let pairs): ["pairs": pairs.map { [$0.key, $0.value, $0.enabled, $0.multiline] as [Any] }]
                case .text(let text): ["text": text]
                case .list(let items): ["list": items]
                }
            return ["block": block.name, "content": content, "source": block.source ?? NSNull(), "written": block.written]
        }
    }
}
