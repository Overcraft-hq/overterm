import XCTest

@testable import OvertermCore
@testable import OvertermE2E

/// A GraphQL schema read from introspection and what a query completes to
/// (`GraphQLSchema`), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md). The first schema is the echo server's, which the
/// completion cases use.
final class APIGraphQLAnswerTests: XCTestCase {
    static let schemas: [String] = [
        E2EEchoServer.graphQLSchema,
        #"{"data": {"__schema": {"queryType": {"name": "Q"}, "mutationType": null, "types": [{"kind": "OBJECT", "name": "Q", "fields": [{"name": "a", "type": {"kind": "NON_NULL", "name": null, "ofType": null}, "args": null, "isDeprecated": true}, {"name": "b", "type": {"kind": "LIST", "ofType": {"kind": "SCALAR", "name": "Int"}}, "isDeprecated": true, "deprecationReason": "use a"}, {"type": {}}]}, {"kind": "ENUM", "name": "E", "enumValues": [{"name": "X"}, {"no": 1}], "description": "An enum"}, {"kind": "INPUT_OBJECT", "name": "In", "inputFields": [{"name": "n", "type": {"kind": "SCALAR", "name": "Int"}, "defaultValue": "3", "description": "n"}]}, {"kind": "SCALAR", "name": "Q", "description": "the same name again"}, {"name": null}, {"kind": "UNION", "name": "U", "possibleTypes": [{"name": "Q"}], "interfaces": [{"name": "I"}]}, {"kind": "OBJECT", "name": "__Type"}], "subscriptionType": {"name": "Q"}}}}"#,
        #"{"errors": [{"message": "introspection is disabled"}, {"message": "and more"}, {"code": 1}]}"#,
        #"{"errors": []}"#,
        #"{"data": {}}"#,
        "<html>",
        "[1]",
        String(repeating: "é", count: 200),
    ]

    static let queries: [String] = [
        "", "{ ", "query Q { user(id: 1) { ", "query { user(id: 1) { posts { ", "query { user(id: 1) { posts { title } ", "mutation { ", "{ user(",
        "{ me: user(id: 2) { ", "query Q($id: ", "{ user { ... on ", "{ user(id: \"a { b\") { ", "# { \n{ ", "{ user(id: 1) { na", "{ us", "mutation { rename(",
        "que", "query Q($id: I", "subscription { ", "{ user(id: \"\"\"x { \"\"\") { ", "{ user(id: \"\\\" {\") { ", "{ user { posts(", "{ user(a: (1)) { ",
        "{ nope { ", "{ user { name } } ", "}}} { ", "{ user { __", "fragment F on User { po", "{ user(id: 1, ", "query ($a: Int, $b: ", "{ üser { ",
        "{ user { id\n  na", "{ user", "{ Us",
    ]

    static func ref(_ ref: GraphQLSchema.TypeRef) -> [String: Any] {
        ["kind": ref.kind, "name": ref.name ?? NSNull(), "ofType": ref.ofType.map(Self.ref), "display": ref.display, "named": ref.named ?? NSNull()]
    }

    static func argument(_ argument: GraphQLSchema.Argument) -> [String: Any] {
        [
            "name": argument.name, "type": ref(argument.type), "description": argument.description ?? NSNull(),
            "defaultValue": argument.defaultValue ?? NSNull(),
        ]
    }

    static func model(_ schema: GraphQLSchema) -> [String: Any] {
        [
            "queryType": schema.queryType ?? NSNull(), "mutationType": schema.mutationType ?? NSNull(),
            "subscriptionType": schema.subscriptionType ?? NSNull(), "browsable": schema.browsable.map(\.name),
            "types": schema.types.keys.sorted().map { key -> [String: Any] in
                let type = schema.types[key]!
                return [
                    "kind": type.kind, "name": type.name, "description": type.description ?? NSNull(), "isComposite": type.isComposite,
                    "fields": type.fields.map { field -> [String: Any] in
                        [
                            "name": field.name, "type": ref(field.type), "arguments": field.arguments.map(argument),
                            "description": field.description ?? NSNull(), "deprecation": field.deprecation ?? NSNull(),
                        ]
                    },
                    "inputFields": type.inputFields.map(argument), "enumValues": type.enumValues, "interfaces": type.interfaces,
                    "possibleTypes": type.possibleTypes,
                ]
            },
        ]
    }

    static func place(_ place: GraphQLSchema.Place) -> Any {
        switch place {
        case .field(let type): ["field": type]
        case .argument(let type, let field): ["argument": [type, field]]
        case .type: "type"
        case .document: "document"
        }
    }

    func testIntrospectionRead() {
        SharedAnswers.check(
            "api", "graphql-schema",
            Self.schemas.map { text in
                do {
                    return SharedAnswers.Case(["text": text], Self.model(try GraphQLSchema.parse(Data(text.utf8))))
                } catch {
                    return SharedAnswers.Case(["text": text], ["error": error.localizedDescription])
                }
            })
    }

    func testTheIntrospectionQuery() {
        SharedAnswers.check("api", "graphql-query", [SharedAnswers.Case(["query": "introspection"], GraphQLSchema.introspectionQuery)])
    }

    func testWhatAQueryCompletesTo() throws {
        let schema = try GraphQLSchema.parse(Data(Self.schemas[0].utf8))
        SharedAnswers.check(
            "api", "graphql-complete",
            Self.queries.map { query in
                let completed = schema.complete(before: query)
                return SharedAnswers.Case(
                    ["before": query],
                    [
                        "place": Self.place(schema.place(before: query)), "typed": completed.typed,
                        "candidates": completed.candidates.map { [$0.label, $0.detail] },
                    ])
            })
    }
}
