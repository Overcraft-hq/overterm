import XCTest

@testable import OvertermAPI
@testable import OvertermCore

/// API-G12: Prettify for a GraphQL query.
final class GraphQLFormatTests: XCTestCase {
    func testAQueryIsLaidOutAFieldALine() {
        let query = #"query Q($id: ID!,$n: Int=5){user(id:$id first:10){name ...F posts{title}}} fragment F on User{id}"#
        XCTAssertEqual(
            GraphQLFormat.format(query),
            """
            query Q($id: ID!, $n: Int = 5) {
              user(id: $id, first: 10) {
                name
                ...F
                posts {
                  title
                }
              }
            }

            fragment F on User {
              id
            }
            """)
    }

    func testInlineFragmentsDirectivesValuesAndComments() {
        let query = """
            # who
            mutation { rename(input:{id:1,tags:["a" "b"]},note:\"\"\"x, y\"\"\") @log { ... on User { name @include(if: $all) } } }
            """
        XCTAssertEqual(
            GraphQLFormat.format(query),
            """
            # who
            mutation {
              rename(input: {id: 1, tags: ["a", "b"]}, note: \"\"\"x, y\"\"\") @log {
                ... on User {
                  name @include(if: $all)
                }
              }
            }
            """)
    }

    func testItIsTheSameTheSecondTimeAndKeepsEveryToken() {
        let query = #"{ a(x: -1.5e+3, s: "q, \"r\"") { b c } d }"#
        let once = GraphQLFormat.format(query)
        XCTAssertEqual(GraphQLFormat.format(once), once)
        XCTAssertEqual(
            GraphQLFormat.tokens(once).filter { $0 != .punctuator(",") }, GraphQLFormat.tokens(query).filter { $0 != .punctuator(",") })
        XCTAssertTrue(once.contains(#"s: "q, \"r\"""#), once)
    }

    @MainActor
    func testPrettifyLaysOutAGraphQLBody() {
        var file = BruFile.newGraphQLRequest(name: "Q", url: "http://x/graphql", seq: 1)
        file.setBody(.graphql, "{user{name}}")
        file.graphQLVariables = #"{"a":1}"#
        let model = APIRequestModel(url: URL(fileURLWithPath: "/tmp/Q.bru"), text: file.text, workspace: nil)
        model.prettifyBody()
        XCTAssertEqual(model.file.body(.graphql), "{\n  user {\n    name\n  }\n}")
        XCTAssertEqual(model.file.graphQLVariables, "{\n  \"a\": 1\n}")
        XCTAssertNil(model.prettifyProblem)
    }
}
