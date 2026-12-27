import XCTest

@testable import OvertermDatabase

/// Neo4j's console and its answers, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md).
final class DatabaseCypherAnswerTests: XCTestCase {
    private func orNull(_ text: String?) -> Any { text.map { $0 as Any } ?? NSNull() }

    static let statements = [
        ":use movies", ":use movies\nMATCH (a)-[r:`ACTED IN`]->(b) RETURN a, r, b LIMIT 5", ":use shop\r\nMATCH (n) RETURN n", ":use  `odd`;", ":use", ":USE x\n",
        "CALL `apoc`.`create`.`node`(['A'], {})", "CALL apoc . create.node(['A'], {})", "CALL apoc.create.node(['A'], {})", "CALL apoc.cypher.doIt('x', {})",
        "CALL db.createLabel('OtSneaky')", "CALL db.labels() YIELD label RETURN label", "CALL db.labels()", "CALL db.schema.visualization()",
        "CREATE (a:OtPerson {name: 'Ann', age: 31})-[:OT_KNOWS {since: 2020}]->(b:OtPerson {name: 'Bob'}) RETURN a, b", "CREATE (n:Person)\nRETURN n",
        "DROP DATABASE shop", "DROP INDEX i", "drop role admin", "LOAD CSV FROM 'file:///x' AS row RETURN row", "LOAD\tCSV WITH HEADERS FROM 'x' AS r",
        "MATCH ()-[r:`ACTED IN`]->() RETURN r", "MATCH (n RETURN n", "MATCH (n) /*/ ' */ DELETE n //'", "MATCH (n) CALL (n) { RETURN 1 AS x } RETURN x",
        "MATCH (n) CALL { WITH n RETURN 1 AS x } RETURN x", "MATCH (n) CALL { WITH n RETURN n } IN TRANSACTIONS RETURN n", "MATCH (n) DELETE n",
        "MATCH (n) DETACH DELETE n", "MATCH (n) DETACH/**/DELETE n", "MATCH (n) D\\u0045LETE n", "MATCH (n) RETURN '\\u0027 DELETE n //'",
        "MATCH (n) RETURN 'a\u{301}' AS a, '\\' ' DELETE n", "MATCH (n) RETURN n", "MATCH (n) RETURN n.call, 'CALL x.y()' /* DELETE */",
        "MATCH (n) RETURN n.set, n.`delete`, $merge", "MATCH (n) SET n.a = 1", "MATCH (n) WITH n, 4/* a *// 2 AS x DELETE n", "MATCH (n:Create) RETURN n",
        "MATCH (n:Person {name: 'a'}) DELETE n", "MATCH (n:Person {name: 'a;b'}) RETURN n", "MATCH (n:Person) DETACH DELETE n", "MATCH (n:Person) RETURN n LIMIT 100",
        "MATCH (n:Person) WHERE n.name = 'CREATE' RETURN n", "MATCH (n:`a`` ' `) DELETE n //'", "MATCH (n:`it's`) RETURN n", "RETURN {call: 1, b: 2} AS result",
        "SHOW INDEXES", "UNWIND range(1, 5) AS x RETURN x", "merge (n:A)", "MATCH (n) DELETE n LIMIT 5", "MATCH (n)\r DELETE n", "CALL dbms.components() YIELD name",
        "CALL {call: 1}", "MATCH (n) SETTINGS", "MATCH (n) RETURN n.startDate", "x.CREATE", "MATCH (n) RETURN n // CREATE\nLIMIT 1", "",
        "MATCH (a) RETURN a;\nMATCH (b) RETURN b\n\nMATCH (c)\n  \nRETURN c", "MATCH (n) RETURN \"semi;colon\", `back;tick`, 'it\\'s; ok'",
    ]

    func testCypher() {
        SharedAnswers.check(
            "database", "console-cypher",
            Self.statements.map { statement in
                let use = CypherText.use(statement)
                let answer: [String: Any] = [
                    "statements": CypherText.statements(in: statement).map { [$0.location, $0.length] }, "verb": CypherText.verb(of: statement),
                    "only-reads": CypherText.onlyReads(statement), "agent-reads": CypherText.agentReads(statement), "danger": orNull(CypherText.danger(of: statement)),
                    "subject": orNull(CypherText.subject(of: statement)), "stripped": CypherText.stripped(statement),
                    "procedures": CypherText.procedures(CypherText.stripped(statement)),
                    "use": use.map { [$0.database, $0.rest] as Any } ?? NSNull(),
                ]
                return SharedAnswers.Case(["statement": statement], answer)
            })
        let names = ["Person", "ACTED IN", "it`s", "_x9", "9x", "", "[:KNOWS]", "[:]", "[:A"]
        SharedAnswers.check(
            "database", "cypher-names",
            names.map { name in
                var connection = DatabaseConnection(name: "n", kind: .neo4j)
                connection.database = name == "Person" ? "movies" : ""
                let table = CatalogTable(schema: name == "_x9" ? "other" : "neo4j", name: name)
                return SharedAnswers.Case(
                    ["name": name],
                    [
                        "name": CypherText.name(name), "relationship": orNull(CypherText.relationshipType(name)),
                        "browse": CypherText.browse(table, connection: connection, limit: 25), "database": connection.database, "schema": table.schema,
                    ])
            })
    }

    func testAnswers() {
        let answers = [
            #"{"results": [{"columns": ["a", "r", "n", "p"], "data": [{"row": [{"name": "Ann", "age": 31}, {"since": 2020}, 1.5, [{"x": 1}, {}, {"y": "z"}]], "meta": [{"id": 1, "type": "node"}, {"id": 7, "type": "relationship"}, null, [{"id": 1, "type": "node"}, {"id": 7, "type": "relationship"}, {"id": 2, "type": "node"}]], "graph": {"nodes": [{"id": "1", "labels": ["Person", "Actor"]}, {"id": "2", "labels": []}], "relationships": [{"id": "7", "type": "KNOWS"}]}}, {"row": [null, true, "text"], "meta": []}], "stats": {"contains_updates": true, "nodes_created": 2, "properties_set": 10, "relationships_created": 0, "contains_system_updates": false}}], "errors": []}"#,
            #"{"results": [], "errors": [{"code": "Neo.ClientError.Statement.SyntaxError", "message": "Invalid input"}]}"#,
            #"{"data": {"fields": ["n", "r", "x"], "values": [[{"elementId": "4:a:1", "labels": ["P"], "properties": {"k": "v"}}, {"elementId": "5:a:2", "type": "T", "startNodeElementId": "x", "properties": {}}, [1, {"elementId": "e", "labels": [], "properties": {"q": 2.0}}]], [3]]}, "counters": {"containsUpdates": true, "nodesCreated": 1, "propertiesSet": 3, "labelsAdded": 0}}"#,
            #"{"data": {"fields": [], "values": []}}"#, "not json", #"{"results": [{"columns": ["x"], "data": [{"row": [1]}, {"row": [2]}, {"row": [3]}]}]}"#,
        ]
        var cases: [SharedAnswers.Case] = []
        for text in answers {
            for limit in [2, 100] {
                let answer: Any
                do {
                    let parsed = try Neo4jParse.answer(Data(text.utf8), limit: limit)
                    answer =
                        [
                            "columns": parsed.result.columns, "types": parsed.result.types, "rows": parsed.result.rows.map { $0.map(orNull) },
                            "truncated": parsed.result.truncated, "message": orNull(parsed.result.message), "errors": parsed.errors.map { [$0.code, $0.message] },
                            "raw-rows": Neo4jParse.rawRows(Data(text.utf8)).count,
                        ] as [String: Any]
                } catch {
                    answer = ["error": error.localizedDescription]
                }
                cases.append(SharedAnswers.Case(["data": text, "limit": limit], answer))
            }
        }
        SharedAnswers.check("database", "neo4j-answers", cases)
        let errors: [(String, String)] = [
            ("Neo.ClientError.Security.Unauthorized", "bad"), ("Neo.ClientError.Security.AuthenticationRateLimit", "slow"),
            ("Neo.ClientError.Security.CredentialsExpired", "x"), ("Neo.ClientError.Database.DatabaseNotFound", "shop"),
            ("Neo.ClientError.Statement.AccessMode", "write"), ("Neo.ClientError.Security.Forbidden", "no"), ("Other", "said"),
        ]
        SharedAnswers.check(
            "database", "neo4j-errors", errors.map { SharedAnswers.Case(["code": $0.0, "message": $0.1], Neo4jParse.explain($0.0, $0.1)) })
    }
}
