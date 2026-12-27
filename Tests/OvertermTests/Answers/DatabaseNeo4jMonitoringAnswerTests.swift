import XCTest

@testable import OvertermDatabase

/// Neo4j's Server page (`Neo4jOps`, `Neo4jTransaction`), for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseNeo4jMonitoringAnswerTests: XCTestCase {
    private typealias J = MonitoringJSON

    private let transactional =
        #"{"results":[{"columns":["transactionId","currentQuery","username","database","clientAddress","status","elapsedTime","metaData","protocol","transactionId"],"data":[{"row":["neo4j-transaction-1","MATCH (n) SET n.x = 1","ot","neo4j","10.0.0.2:5555","Running","PT1M3.5S",{"app":"worker"},"bolt","dup"]},{"row":["neo4j-transaction-2","MATCH (n) SET n.x = 2","app","neo4j","10.0.0.3:5556","Blocked by: [neo4j-transaction-1, neo4j-transaction-9 ]",12.5,null,"http"]},{"row":["neo4j-transaction-3","  SHOW TRANSACTIONS YIELD *\n","ot","system",null,"Running","P1DT2H",{},null]},{"row":["neo4j-transaction-4","","ot","neo4j",null,"Blocked by: []","PT0.25S",null,null]},{"row":["neo4j-transaction-5",null,null,null,null,null,"bad",null,null]},{"row":[7]}],"errors":[]}]}"#
    private let query =
        #"{"data":{"fields":["transactionId","currentQuery","username","elapsedTimeMillis","status"],"values":[["q-1","RETURN 1","ot",2500,"Blocked by:[q-2]"],["q-2","CALL x()","app",null,"Running"]]}}"#

    func testTransactions() {
        var cases: [SharedAnswers.Case] = []
        for text in [transactional, query, "{}", "not json"] {
            let records = Neo4jOps.records(Data(text.utf8))
            let transactions = Neo4jOps.transactions(records, user: "ot")
            cases.append(
                SharedAnswers.Case(
                    text,
                    [
                        "records": records.count, "sessions": transactions.map { J.session($0.activity) }, "locks": Neo4jOps.waits(transactions).map(J.lock),
                        "running": transactions.filter { !$0.isOwn && !($0.query ?? "").isEmpty }.map { transaction in
                            J.slow(
                                SlowQuery(
                                    id: transaction.id, statement: transaction.query ?? "", calls: 1, total: transaction.seconds ?? 0,
                                    mean: transaction.seconds ?? 0, database: transaction.database, user: transaction.user))
                        },
                    ]))
        }
        SharedAnswers.check("database", "monitoring-neo4j-transactions", cases)
        let durations = ["PT1M3.5S", "P1DT2H", "P1Y2M3W", "PT-5S", "P", "PX", "1h", "PT1.5.5S", "PT1M", "P2M"]
        SharedAnswers.check(
            "database", "monitoring-neo4j-durations",
            durations.map { SharedAnswers.Case($0, Neo4jOps.duration($0).map { J.number($0) } ?? NSNull()) }
                + [SharedAnswers.Case(["number": 3.25], Neo4jOps.duration(NSNumber(value: 3.25)).map { J.number($0) } ?? NSNull())])
        let sessions = [
            DatabaseActivity(id: "neo4j-transaction-1", user: "ot", database: "neo4j", client: "10.0.0.2:5555", statement: "MATCH (n)\n SET n.x = 1"),
            DatabaseActivity(id: "it's \\ odd"),
        ]
        SharedAnswers.check(
            "database", "monitoring-neo4j-stops",
            sessions.map { SharedAnswers.Case(J.session($0), (Neo4jDriver.sessionStops(for: $0, kind: .neo4j) ?? []).map(J.stop)) })
    }

    func testStoreSize() {
        let rows = [
            #"[{"name":"org.neo4j:instance=kernel#0,name=Store sizes,database=neo4j","attributes":{"TotalStoreSize":{"value":1048576}}},{"name":"org.neo4j:name=Store sizes,database=other","attributes":{"TotalStoreSize":{"value":5}}}]"#,
            #"[{"name":"org.neo4j:name=Store sizes","attributes":{"TotalStoreSize":{"value":2048}}}]"#,
            #"[{"name":"neo4j:name=neo4j.neo4j.store.size.total","attributes":{"Value":{"value":4096.0}}}]"#,
            #"[{"name":"org.neo4j:name=Store sizes,database=other","attributes":{"TotalStoreSize":{"value":5}}},{"name":"x","attributes":{}},{"attributes":3}]"#,
            "[]",
        ]
        SharedAnswers.check(
            "database", "monitoring-neo4j-store",
            rows.map { text in
                let list = (MonitoringJSON.parse(text) as? [[String: Any]]) ?? []
                return SharedAnswers.Case(text, Neo4jOps.storeSize(list, database: "neo4j").map { $0 as Any } ?? NSNull())
            })
    }
}
