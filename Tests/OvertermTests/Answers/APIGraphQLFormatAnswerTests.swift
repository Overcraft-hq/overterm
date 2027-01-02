import Foundation
import XCTest

@testable import OvertermCore

/// GraphQL's Prettify, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): a document's tokens and how it is laid out.
/// Every document is made up.
final class APIGraphQLFormatAnswerTests: XCTestCase {
    private static let documents = [
        #"query Q($id: ID!,$n: Int=5){user(id:$id first:10){name ...F posts{title}}} fragment F on User{id}"#,
        "# who\nmutation { rename(input:{id:1,tags:[\"a\" \"b\"]},note:\"\"\"x, y\"\"\") @log { ... on User { name @include(if: $all) } } }",
        #"{ a(x: -1.5e+3, s: "q, \"r\"") { b c } d }"#,
        "",
        "   \n\t ",
        "{user{name}}",
        "{ a { b { c { d } } } }",
        "query { a } query { b }",
        "{ a } { b }",
        "subscription S { onEvent(filter: {kinds: [A, B], since: null}) { id } }",
        "query ($ids: [ID!]! = [\"1\", \"2\"]) { nodes(ids: $ids) { __typename ... on Node { id } } }",
        "type Query { a: [Int!]! } union U = A | B input I { x: Int = 1 }",
        "schema @link(url: \"x\") { query: Query }",
        "directive @d on FIELD | FRAGMENT_SPREAD",
        "{ a(b: \"\"\"line one\n  \\\"\"\" escaped\n\"\"\") }",
        "{ a(b: \"unterminated) }",
        "{ a(b: \"\"\"open block) }",
        "{ a # trailing comment\n b }",
        "{ a # comment with crlf\r\n b }",
        "{ a(s: \"x\r\ny\") b }",
        "\u{FEFF}{ a }",
        "{ a(n: 1e10, m: -0.5E-3, k: --1) }",
        "{ héllo wörld }",
        "{ a(x: [[1 2] [3, 4]], o: {p: {q: 1} r: 2}) }",
        "{ ...F ...G @skip(if: true) }",
        "{ a } }}} ((( ]]]",
        "{ a(\n  x: 1\n  y: 2\n) }",
        "query Q($a: Int $b: String) { f(a: $a b: $b) }",
        "{ a,,, b ,c }",
        "{ e\u{301}a }",
        "{ a }\u{0301}",
        "fragment A on T { x } fragment B on T { y }",
        "extend type T @key(fields: \"id\") { id: ID! }",
        "{ a(b: $c) @d(e: $f, g: 2) }",
        "{ field(arg: ENUM_VALUE) { alias: name } }",
        "{ a(x: \"\\\\\") b }",
        "{ x } # last\n",
    ]

    private static func json(_ token: GraphQLFormat.Token) -> [String: Any] {
        switch token {
        case .name(let text): ["name": text]
        case .value(let text): ["value": text]
        case .punctuator(let text): ["punctuator": text]
        case .comment(let text): ["comment": text]
        }
    }

    func testTokens() {
        SharedAnswers.check(
            "api", "graphql-tokens", Self.documents.map { SharedAnswers.Case(["text": $0], GraphQLFormat.tokens($0).map(Self.json)) })
    }

    func testFormat() {
        SharedAnswers.check(
            "api", "graphql-format",
            Self.documents.map { text in
                let once = GraphQLFormat.format(text)
                return SharedAnswers.Case(["text": text], ["once": once, "twice": GraphQLFormat.format(once)])
            })
    }
}
