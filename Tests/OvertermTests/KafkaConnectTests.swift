import XCTest

@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker

/// Kafka Connect's and ksqlDB's console languages and answers — offline;
/// their drivers against `FakeKafkaREST`, always; against Confluent's
/// images when OVERTERM_DB_TESTS=1 and `Scripts/database-test-servers.sh
/// kafka` runs them (Connect on :58083, ksqlDB on :58088).
final class KafkaConnectTests: XCTestCase {
    // MARK: Connect's language

    private func statements(_ text: String) -> [String] {
        let ns = text as NSString
        return ConnectText.statements(in: text).map { ns.substring(with: $0) }
    }

    func testConnectStatements() {
        let text = """
            # a comment
            CONNECTORS
            CREATE orders-sink {
              "connector.class": "FileStreamSink",
              "topics": "orders"
            }

            STATUS orders-sink
            """
        XCTAssertEqual(
            statements(text),
            ["CONNECTORS", "CREATE orders-sink {\n  \"connector.class\": \"FileStreamSink\",\n  \"topics\": \"orders\"\n}", "STATUS orders-sink"])
    }

    func testConnectParse() throws {
        XCTAssertEqual(try ConnectText.parse("connectors"), .connectors)
        XCTAssertEqual(try ConnectText.parse("STATUS \"my sink\""), .status("my sink"))
        XCTAssertEqual(try ConnectText.parse("RESTART s"), .restart("s", task: nil, onlyFailed: false))
        XCTAssertEqual(try ConnectText.parse("RESTART s FAILED"), .restart("s", task: nil, onlyFailed: true))
        XCTAssertEqual(try ConnectText.parse("RESTART s TASK 2"), .restart("s", task: 2, onlyFailed: false))
        XCTAssertEqual(try ConnectText.parse(#"CREATE s {"tasks.max": 2, "topics": "t"}"#), .create(name: "s", config: ["tasks.max": "2", "topics": "t"]))
        XCTAssertEqual(try ConnectText.parse(#"CREATE {"name": "s", "config": {"topics": "t"}}"#), .create(name: "s", config: ["topics": "t"]))
        XCTAssertEqual(try ConnectText.parse(#"UPDATE s {"topics": "u"}"#), .update(name: "s", config: ["topics": "u"]))
        XCTAssertThrowsError(try ConnectText.parse("RESTART s TASK x"))
        XCTAssertThrowsError(try ConnectText.parse("STATUS"))
        XCTAssertThrowsError(try ConnectText.parse("FROBNICATE s"))
        XCTAssertThrowsError(try ConnectText.parse(#"CREATE s {"nested": {"a": 1}}"#))
        // A value still masked, as CONFIG showed it, is never written back.
        XCTAssertThrowsError(try ConnectText.parse(#"UPDATE s {"connection.password": "••••••"}"#)) { error in
            XCTAssertTrue((error as? ConnectText.Problem)?.message.contains("still masked") == true)
        }
        // The tree's statements read back as what they say.
        for command: ConnectText.Command in [
            .status("a b"), .pause("x"), .restart("x", task: 1, onlyFailed: false), .restart("x", task: nil, onlyFailed: true), .delete("x"),
            .create(name: "x", config: ["a": "1"]),
        ] {
            XCTAssertEqual(try ConnectText.parse(ConnectText.statement(command)), command)
        }
    }

    func testConnectWritesAndAsking() {
        for read in ["INFO", "CONNECTORS", "STATUS s", "CONFIG s", "PLUGINS"] {
            XCTAssertTrue(DatabaseKind.kafkaConnect.onlyReads(read), read)
            XCTAssertTrue(DatabaseKind.kafkaConnect.agentReads(read), read)
        }
        for write in [#"CREATE s {"a": "b"}"#, #"UPDATE s {"a": "b"}"#, "PAUSE s", "RESUME s", "RESTART s", "RESTART s TASK 0", "DELETE s"] {
            XCTAssertFalse(DatabaseKind.kafkaConnect.onlyReads(write), write)
            XCTAssertFalse(DatabaseKind.kafkaConnect.agentReads(write), write)
        }
        XCTAssertEqual(DatabaseKind.kafkaConnect.typedName(of: "DELETE orders-sink"), "orders-sink")
        XCTAssertNil(DatabaseKind.kafkaConnect.typedName(of: "PAUSE orders-sink"))
        XCTAssertNotNil(DatabaseKind.kafkaConnect.danger(of: "DELETE s"))
        XCTAssertNil(DatabaseKind.kafkaConnect.danger(of: "PAUSE s"))
        XCTAssertEqual(DatabaseKind.kafkaConnect.verb(of: "restart s task 1"), "RESTART")
        XCTAssertEqual(DatabaseKind.kafkaConnect.subject(of: "STATUS s"), "s")
        XCTAssertEqual(DatabaseKind.kafkaConnect.defaultSchema, ConnectText.connectorsSchema)
    }

    // MARK: Connect's answers

    private let connectorsFixture = Data(
        #"""
        {"orders-sink": {"status": {"name": "orders-sink", "type": "sink",
            "connector": {"state": "RUNNING", "worker_id": "10.0.0.1:8083"},
            "tasks": [{"id": 1, "state": "FAILED", "worker_id": "10.0.0.2:8083",
                       "trace": "org.apache.kafka.connect.errors.ConnectException: jdbc:postgresql://app:hunter2@db/shop refused\n\tat Foo.bar"},
                      {"id": 0, "state": "RUNNING", "worker_id": "10.0.0.1:8083"}]},
          "info": {"name": "orders-sink", "type": "sink", "config": {"connector.class": "io.confluent.JdbcSinkConnector"}, "tasks": []}},
         "a-source": {"status": {"name": "a-source", "type": "source", "connector": {"state": "PAUSED", "worker_id": "w"}, "tasks": []}}}
        """#.utf8)

    func testConnectorsDecoded() throws {
        let all = try ConnectText.connectors(connectorsFixture)
        XCTAssertEqual(all.map(\.name), ["a-source", "orders-sink"])
        let sink = all[1]
        XCTAssertEqual(sink.tasks.map(\.id), [0, 1])
        XCTAssertEqual(sink.running, 1)
        XCTAssertEqual(sink.detail, "sink · RUNNING · 1/2 tasks")
        XCTAssertEqual(sink.connectorClass, "io.confluent.JdbcSinkConnector")
        // A URL's password in a trace is masked.
        XCTAssertFalse(sink.firstError?.contains("hunter2") ?? true, sink.firstError ?? "")
        XCTAssertTrue(sink.firstError?.hasPrefix("org.apache.kafka.connect.errors.ConnectException") == true)
        let rows = ConnectText.connectorRows(all)
        XCTAssertEqual(rows.rows[1].prefix(4), ["orders-sink", "sink", "RUNNING", "1/2"])
        // An old worker's names alone.
        XCTAssertEqual(try ConnectText.connectors(Data(#"["b","a"]"#.utf8)).map(\.name), ["a", "b"])
    }

    func testStatusAndConfig() throws {
        let status = try ConnectText.status(
            Data(
                #"{"name":"s","type":"sink","connector":{"state":"RUNNING","worker_id":"w"},"tasks":[{"id":0,"state":"FAILED","worker_id":"w","trace":"boom\n\tat x"}]}"#
                    .utf8))
        XCTAssertEqual(status.columns, ["of", "state", "worker", "trace"])
        XCTAssertEqual(status.rows.map { $0[0] }, ["connector", "task 0"])
        XCTAssertEqual(status.rows[1][3], "boom\n\tat x")
        XCTAssertTrue(status.message?.contains("1 failed") == true, status.message ?? "")

        let config = try ConnectText.config(
            Data(
                #"""
                {"connection.url": "jdbc:postgresql://u:pw@db/shop", "connection.password": "hunter2", "key.converter": "StringConverter",
                 "sasl.jaas.config": "PlainLoginModule required username=\"u\" password=\"p\";", "aws.secret.access.key": "${file:/s.properties:key}",
                 "tasks.max": 2}
                """#.utf8))
        let values = Dictionary(uniqueKeysWithValues: config.rows.map { ($0[0]!, $0[1] ?? "") })
        XCTAssertEqual(values["connection.password"], ConnectText.masked)
        XCTAssertEqual(values["sasl.jaas.config"], ConnectText.masked)
        XCTAssertEqual(values["key.converter"], "StringConverter", "a converter's key is no secret")
        XCTAssertEqual(values["aws.secret.access.key"], "${file:/s.properties:key}", "a reference names where the secret is")
        XCTAssertFalse(values["connection.url"]?.contains("pw") ?? true)
        XCTAssertEqual(values["tasks.max"], "2")
        XCTAssertEqual(config.message, "2 secret-looking values masked.")

        let plugins = try ConnectText.pluginTables(Data(#"[{"class":"b.Sink","type":"sink","version":"1"},{"class":"a.Source","type":"source"}]"#.utf8))
        XCTAssertEqual(plugins.map(\.name), ["a.Source", "b.Sink"])
        XCTAssertEqual(plugins[1].detail, "sink · 1")
    }

    // MARK: ksqlDB's language

    func testKsqlVerbs() {
        XCTAssertTrue(DatabaseKind.ksqldb.onlyReads("-- a comment\nSHOW STREAMS"))
        XCTAssertTrue(DatabaseKind.ksqldb.onlyReads("select * from orders emit changes"))
        XCTAssertTrue(DatabaseKind.ksqldb.agentReads("DESCRIBE orders"))
        for write in ["TERMINATE CSAS_1", "CREATE STREAM s AS SELECT * FROM t", "DROP TABLE t DELETE TOPIC", "INSERT INTO s VALUES (1)"] {
            XCTAssertFalse(DatabaseKind.ksqldb.onlyReads(write), write)
            XCTAssertFalse(DatabaseKind.ksqldb.agentReads(write), write)
        }
        XCTAssertEqual(DatabaseKind.ksqldb.verb(of: "create stream s as select 1"), "CREATE STREAM")
        XCTAssertEqual(DatabaseKind.ksqldb.verb(of: "TERMINATE q"), "TERMINATE")
        XCTAssertNotNil(DatabaseKind.ksqldb.danger(of: "TERMINATE CSAS_1"))
        XCTAssertTrue(DatabaseKind.ksqldb.danger(of: "DROP TABLE t DELETE TOPIC")?.contains("every message") == true)
        XCTAssertNil(DatabaseKind.ksqldb.danger(of: "SHOW QUERIES"))
        XCTAssertEqual(DatabaseKind.ksqldb.subject(of: "SELECT * FROM ORDERS WHERE ID = 'a'"), "ORDERS")
        XCTAssertEqual(DatabaseKind.ksqldb.subject(of: "TERMINATE CSAS_1;"), "CSAS_1")
        XCTAssertTrue(KsqlText.isPush("SELECT * FROM s EMIT  CHANGES LIMIT 3"))
        XCTAssertFalse(KsqlText.isPush("SELECT * FROM t WHERE id = 1"))
        XCTAssertTrue(KsqlText.isQuery("print 'orders' from beginning"))
        XCTAssertEqual(KsqlText.identifier("ORDERS"), "ORDERS")
        XCTAssertEqual(KsqlText.identifier("orders"), "`orders`")
        let ns = "SHOW STREAMS; SELECT ';' FROM t;" as NSString
        XCTAssertEqual(DatabaseKind.ksqldb.statements(in: ns as String).map(ns.substring), ["SHOW STREAMS", "SELECT ';' FROM t"])
    }

    func testKsqlAnswers() throws {
        let streams = try KsqlText.result(
            Data(
                #"[{"@type":"streams","statementText":"SHOW STREAMS;","streams":[{"type":"STREAM","name":"PAGEVIEWS","topic":"pageviews","keyFormat":"KAFKA","valueFormat":"JSON","isWindowed":false}],"warnings":[{"message":"careful"}]}]"#
                    .utf8))
        XCTAssertEqual(streams.rows, [["PAGEVIEWS", "pageviews", "KAFKA", "JSON", "false"]])
        XCTAssertEqual(streams.message, "careful")
        let queries = try KsqlText.result(
            Data(
                #"[{"@type":"queries","queries":[{"id":"CSAS_X_1","queryType":"PERSISTENT","statusCount":{"RUNNING":1},"sinks":["X"],"sinkKafkaTopics":["x"],"queryString":"CREATE STREAM X AS SELECT 1;"}]}]"#
                    .utf8))
        XCTAssertEqual(queries.rows.first?.prefix(4), ["CSAS_X_1", "PERSISTENT", "RUNNING 1", "X"])
        let status = try KsqlText.result(Data(#"[{"@type":"currentStatus","commandStatus":{"status":"SUCCESS","message":"Query terminated."}}]"#.utf8))
        XCTAssertEqual(status.message, "Query terminated.")
        XCTAssertFalse(status.hasRows)
        XCTAssertThrowsError(try KsqlText.result(Data(#"{"@type":"statement_error","error_code":40001,"message":"No such stream"}"#.utf8))) {
            XCTAssertEqual(($0 as? KsqlText.Problem)?.message, "No such stream")
        }
        let describe = try KsqlText.result(
            Data(
                #"[{"@type":"sourceDescription","sourceDescription":{"name":"ORDERS","type":"STREAM","topic":"orders","keyFormat":"KAFKA","valueFormat":"JSON","fields":[{"name":"ID","schema":{"type":"STRING"},"type":"KEY"},{"name":"AMOUNT","schema":{"type":"DOUBLE"}}],"readQueries":[{"id":"Q1"}],"writeQueries":[]}}]"#
                    .utf8))
        XCTAssertEqual(describe.rows, [["ID", "STRING", "key"], ["AMOUNT", "DOUBLE", ""]])
        XCTAssertEqual(describe.message, "STREAM ORDERS on topic orders (key KAFKA, value JSON); read by Q1.")
        let properties = try KsqlText.result(
            Data(
                #"[{"@type":"properties","properties":[{"name":"ksql.schema.registry.basic.auth.user.info","scope":"KSQL","value":"u:secret"},{"name":"ksql.service.id","scope":"KSQL","value":"x"}]}]"#
                    .utf8))
        XCTAssertEqual(properties.rows[0][2], "u:secret", "user.info's words say no secret; kept as the server says")
        XCTAssertEqual(properties.rows[1][2], "x")
    }

    func testQueryLines() {
        XCTAssertEqual(
            KsqlText.queryLine(#"[{"header":{"queryId":"q1","schema":"`ID` STRING KEY, `S` STRUCT<`A` INT, `B` STRING>, `N` DECIMAL(10, 2)"}},"#),
            .header(queryID: "q1", columns: ["ID", "S", "N"], types: ["STRING KEY", "STRUCT<`A` INT, `B` STRING>", "DECIMAL(10, 2)"]))
        XCTAssertEqual(KsqlText.queryLine(#"{"row":{"columns":["a",1.5,null,{"x":1}]}},"#), .row(["a", "1.5", nil, #"{"x":1}"#]))
        XCTAssertEqual(KsqlText.queryLine(#"{"finalMessage":"Limit Reached"}]"#), .end("Limit Reached"))
        XCTAssertEqual(KsqlText.queryLine(#"{"errorMessage":{"message":"boom"}}"#), .error("boom"))
        XCTAssertEqual(KsqlText.queryLine("rowtime: 2024/01/01, key: a, value: {}, partition: 0"), .text("rowtime: 2024/01/01, key: a, value: {}, partition: 0"))
        XCTAssertNil(KsqlText.queryLine("  "))
        XCTAssertNil(KsqlText.queryLine("["))
    }

    // MARK: Docker

    func testDockerContainers() {
        XCTAssertEqual(DockerDatabaseGuess.kind(of: "confluentinc/cp-kafka-connect:7.9.0")?.0, .kafkaConnect)
        XCTAssertEqual(DockerDatabaseGuess.kind(of: "debezium/connect:2.7")?.0, .kafkaConnect)
        XCTAssertEqual(DockerDatabaseGuess.kind(of: "confluentinc/ksqldb-server:0.29.0")?.0, .ksqldb)
        XCTAssertEqual(DockerDatabaseGuess.kind(of: "confluentinc/cp-ksqldb-server:7.9.0")?.0, .ksqldb)
        XCTAssertNil(DockerDatabaseGuess.kind(of: "confluentinc/ksqldb-cli:0.29.0"))
        XCTAssertEqual(DockerDatabaseGuess.kind(of: "apache/kafka:4.1.0")?.0, .kafka, "a broker stays a broker")
        XCTAssertEqual(DockerDatabaseGuess.kind(of: "confluentinc/cp-kafka-connect:7.9.0")?.port, 8083)
    }

    // MARK: The drivers, against the fake

    private func fake() throws -> FakeKafkaREST {
        let fake = FakeKafkaREST()
        try fake.start()
        addTeardownBlock { fake.stop() }
        return fake
    }

    private func connection(_ kind: DatabaseKind, port: UInt16, readOnly: Bool = false) -> DatabaseConnection {
        var c = DatabaseConnection(name: kind.title, kind: kind)
        c.host = "127.0.0.1"
        c.port = Int(port)
        c.sslMode = .disable
        c.readOnly = readOnly
        return c
    }

    func testConnectDriver() async throws {
        let fake = try fake()
        fake.user = "ot"
        fake.password = "otpass"
        var config = connection(.kafkaConnect, port: fake.port)
        config.user = "ot"
        let wrong = KafkaConnectDriver(config, password: "nope")
        do {
            try await wrong.connect()
            XCTFail("a wrong password connects")
        } catch {
            XCTAssertTrue(error.localizedDescription.contains("401"), error.localizedDescription)
        }
        let driver = KafkaConnectDriver(config, password: "otpass")
        try await driver.connect()
        let schemas = try await driver.schemas()
        XCTAssertEqual(schemas, ["connectors", "plugins"])

        let created = try await driver.execute(#"CREATE "orders sink" {"connector.class": "FileStreamSink", "topics": "orders", "connection.password": "hunter2"}"#, limit: 100)
        XCTAssertEqual(created.affected, 1)
        XCTAssertEqual(fake.connector("orders sink")?.config["topics"], "orders")
        let list = try await driver.execute("CONNECTORS", limit: 100)
        XCTAssertEqual(list.rows.first?.prefix(4), ["orders sink", "sink", "RUNNING", "1/1"])
        let shown = try await driver.execute(#"CONFIG "orders sink""#, limit: 100)
        XCTAssertFalse(shown.rows.contains { $0[1] == "hunter2" }, "a secret is never shown")

        _ = try await driver.execute(#"PAUSE "orders sink""#, limit: 100)
        XCTAssertEqual(fake.connector("orders sink")?.state, "PAUSED")
        _ = try await driver.execute(#"RESUME "orders sink""#, limit: 100)
        XCTAssertEqual(fake.connector("orders sink")?.state, "RUNNING")

        // A failed task: its trace in STATUS, then restarted.
        var failing = fake.connector("orders sink")!
        failing.tasks = ["FAILED"]
        failing.trace = "org.apache.kafka.connect.errors.DataException: bad record"
        fake.put("orders sink", failing)
        let status = try await driver.execute(#"STATUS "orders sink""#, limit: 100)
        XCTAssertEqual(status.rows[1][1], "FAILED")
        XCTAssertTrue(status.rows[1][3]?.contains("DataException") == true)
        let tables = try await driver.tables(in: "connectors")
        XCTAssertEqual(tables.first?.detail, "sink · RUNNING · 0/1 tasks")
        let columns = try await driver.columns(in: "connectors")
        XCTAssertEqual(columns.first?.name, "task 0")
        _ = try await driver.execute(#"RESTART "orders sink" FAILED"#, limit: 100)
        XCTAssertEqual(fake.connector("orders sink")?.tasks, ["RUNNING"])
        XCTAssertTrue(fake.seen.contains { $0.path.contains("/restart?includeTasks=true&onlyFailed=true") }, "\(fake.seen.map(\.path))")
        _ = try await driver.execute(#"RESTART "orders sink" TASK 0"#, limit: 100)

        do {
            _ = try await driver.execute("STATUS nobody", limit: 100)
            XCTFail("a missing connector")
        } catch {
            XCTAssertEqual(error.localizedDescription, "There's no connector nobody.")
        }
        do {
            _ = try await driver.execute(#"CREATE "orders sink" {"topics": "x"}"#, limit: 100)
            XCTFail("made twice")
        } catch {
            XCTAssertTrue(error.localizedDescription.contains("already exists"), error.localizedDescription)
        }

        // A read-only connection refuses every write before it is sent.
        var reading = config
        reading.readOnly = true
        let reader = KafkaConnectDriver(reading, password: "otpass")
        let before = fake.seen.count
        for write in [#"DELETE "orders sink""#, #"PAUSE "orders sink""#, #"RESTART "orders sink""#, #"UPDATE "orders sink" {"a": "b"}"#] {
            do {
                _ = try await reader.execute(write, limit: 100)
                XCTFail("\(write) ran on a read-only connection")
            } catch {
                XCTAssertEqual(error as? DatabaseError, .readOnly(ConnectText.verb(of: write)))
            }
        }
        XCTAssertEqual(fake.seen.count, before, "nothing was sent")

        _ = try await driver.execute(#"DELETE "orders sink""#, limit: 100)
        XCTAssertNil(fake.connector("orders sink"))
        await driver.close()
    }

    func testKsqlDriver() async throws {
        let fake = try fake()
        let driver = KsqlDBDriver(connection(.ksqldb, port: fake.port), password: nil)
        try await driver.connect()
        let streams = try await driver.tables(in: "streams")
        XCTAssertEqual(streams.map(\.name), ["ORDERS"])
        XCTAssertEqual(streams.first?.detail, "orders · JSON")
        let columns = try await driver.columns(in: "streams")
        XCTAssertEqual(columns.map(\.name), ["ID", "AMOUNT"])
        XCTAssertEqual(columns.first?.type, "STRING KEY")
        let queries = try await driver.tables(in: "queries")
        XCTAssertEqual(queries.map(\.name), ["CSAS_ORDERS_JSON_1"])
        let topics = try await driver.tables(in: "topics")
        XCTAssertEqual(topics.first?.detail, "3 partitions")

        let pull = try await driver.execute("SELECT * FROM TOTALS;", limit: 100)
        XCTAssertEqual(pull.columns, ["ID", "AMOUNT"])
        XCTAssertEqual(pull.rows, [["o-0", "0.5"], ["o-1", "1.5"], ["o-2", "2.5"]])
        XCTAssertFalse(pull.truncated)

        // A push query: read for the window, then closed.
        await driver.setPushWindow(1)
        let started = Date()
        let push = try await driver.execute("SELECT * FROM ORDERS EMIT CHANGES;", limit: 100)
        XCTAssertEqual(push.rows.count, 2)
        XCTAssertLessThan(Date().timeIntervalSince(started), 10)
        XCTAssertTrue(push.message?.contains("closed") == true, push.message ?? "")
        // …or at the row limit.
        fake.pushRows = 5
        let limited = try await driver.execute("SELECT * FROM ORDERS EMIT CHANGES;", limit: 3)
        XCTAssertEqual(limited.rows.count, 3)
        XCTAssertTrue(limited.truncated)
        let closed = await eventuallyClosed(fake, atLeast: 2)
        XCTAssertTrue(closed, "the push queries' connections were closed: \(fake.closedQueries)")

        // Stopped: the task cancelled ends it.
        await driver.setPushWindow(30)
        let task = Task { try await driver.execute("SELECT * FROM ORDERS EMIT CHANGES;", limit: 100) }
        try await Task.sleep(nanoseconds: 500_000_000)
        task.cancel()
        let stopped = try await task.value
        XCTAssertEqual(stopped.rows.count, 5)
        XCTAssertLessThan(Date().timeIntervalSince(started), 20)

        do {
            _ = try await driver.execute("SELECT * FROM ORDERS2;", limit: 100)
            XCTFail("a missing stream")
        } catch {
            XCTAssertEqual(error.localizedDescription, "ORDERS2 does not exist.")
        }

        // TERMINATE writes: refused read-only, sent otherwise.
        var reading = connection(.ksqldb, port: fake.port, readOnly: true)
        reading.name = "reader"
        let reader = KsqlDBDriver(reading, password: nil)
        do {
            _ = try await reader.execute("TERMINATE CSAS_ORDERS_JSON_1;", limit: 100)
            XCTFail("a read-only connection terminated a query")
        } catch {
            XCTAssertEqual(error as? DatabaseError, .readOnly("TERMINATE"))
        }
        XCTAssertEqual(fake.runningQueries, ["CSAS_ORDERS_JSON_1"])
        let terminated = try await driver.execute("TERMINATE CSAS_ORDERS_JSON_1;", limit: 100)
        XCTAssertEqual(terminated.message, "Query terminated.")
        XCTAssertEqual(fake.runningQueries, [])
        await driver.close()
    }

    private func eventuallyClosed(_ fake: FakeKafkaREST, atLeast n: Int) async -> Bool {
        for _ in 0..<50 {
            if fake.closedQueries >= n { return true }
            try? await Task.sleep(nanoseconds: 100_000_000)
        }
        return false
    }

    // MARK: Real servers

    /// `Scripts/database-test-servers.sh kafka`'s Connect (:58083) and ksqlDB (:58088).
    func testAgainstRealConnectAndKsqlDB() async throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["OVERTERM_DB_TESTS"] == "1", "OVERTERM_DB_TESTS=1 with Scripts/database-test-servers.sh kafka")
        let connect = KafkaConnectDriver(connection(.kafkaConnect, port: 58083), password: nil)
        try await connect.connect()
        let plugins = try await connect.execute("PLUGINS", limit: 1000)
        XCTAssertTrue(plugins.rows.contains { $0[0]?.contains("FileStreamSink") == true }, "\(plugins.rows)")
        let name = "ot-test-\(UUID().uuidString.prefix(8).lowercased())"
        _ = try await connect.execute(
            #"CREATE \#(name) {"connector.class": "org.apache.kafka.connect.file.FileStreamSinkConnector", "topics": "ot.connect", "file": "/tmp/\#(name).txt", "tasks.max": 1}"#,
            limit: 100)
        var running = false
        for _ in 0..<60 where !running {
            let status = try await connect.execute("STATUS \(name)", limit: 100)
            running = status.rows.count > 1 && status.rows[1][1] == "RUNNING"
            if !running { try await Task.sleep(nanoseconds: 500_000_000) }
        }
        XCTAssertTrue(running, "its task runs")
        _ = try await connect.execute("PAUSE \(name)", limit: 100)
        _ = try await connect.execute("RESUME \(name)", limit: 100)
        _ = try await connect.execute("RESTART \(name)", limit: 100)
        let config = try await connect.execute("CONFIG \(name)", limit: 100)
        XCTAssertTrue(config.rows.contains { $0[0] == "topics" && $0[1] == "ot.connect" })
        _ = try await connect.execute("DELETE \(name)", limit: 100)
        let left = try await connect.tables(in: "connectors")
        XCTAssertFalse(left.contains { $0.name == name })
        await connect.close()

        let ksql = KsqlDBDriver(connection(.ksqldb, port: 58088), password: nil)
        try await ksql.connect()
        let stream = "OT_\(UUID().uuidString.prefix(8).uppercased())"
        _ = try await ksql.execute(
            "CREATE STREAM \(stream) (ID VARCHAR KEY, N INT) WITH (KAFKA_TOPIC='\(stream.lowercased())', VALUE_FORMAT='JSON', PARTITIONS=1);",
            limit: 100)
        _ = try await ksql.execute("INSERT INTO \(stream) (ID, N) VALUES ('a', 1);", limit: 100)
        let streams = try await ksql.tables(in: "streams")
        XCTAssertTrue(streams.contains { $0.name == stream })
        await ksql.setPushWindow(10)
        let push = try await ksql.execute("SELECT * FROM \(stream) EMIT CHANGES LIMIT 1;", limit: 100)
        XCTAssertEqual(push.columns, ["ID", "N"])
        _ = try await ksql.execute("DROP STREAM \(stream) DELETE TOPIC;", limit: 100)
        await ksql.close()
    }
}
