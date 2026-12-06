#if E2E
import AppKit

/// KAFKA-6: Kafka Connect and ksqlDB in the database client, against
/// `FakeKafkaREST` — a connector made, read, paused, restarted, its config
/// merged by UPDATE (asked with each key's old → new) and replaced by
/// REPLACE, and deleted from the console (the delete only once its name is typed), a read-only
/// connection refusing a write, an agent's write asked first; ksqlDB's
/// tree, a pull query's rows, a push query stopped and closed, TERMINATE.
/// The database scenario's.
extension E2ERunner {
    func kafkaRESTChecks() async {
        let fake = FakeKafkaREST()
        do { try fake.start() } catch { return check("a fake Kafka Connect and ksqlDB", false, "\(error)") }
        defer { fake.stop() }
        await connectChecks(fake)
        await ksqlChecks(fake)
    }

    private func ran(_ console: SQLConsole, _ statement: String) async -> QueryResult? {
        console.run([statement])
        _ = await eventually(10) { !console.isRunning && console.current?.sql == statement && console.current?.running == false }
        return console.current?.sql == statement ? console.current?.result : nil
    }

    private func connectChecks(_ fake: FakeKafkaREST) async {
        var connection = DatabaseConnection(name: "Connect", kind: .kafkaConnect)
        connection.host = "127.0.0.1"
        connection.port = Int(fake.port)
        connection.sslMode = .disable
        let model = DatabaseModel.shared
        try? model.store.save(connection)
        let session = model.session(connection)
        await session.open()
        check("a Kafka Connect connection opens", session.state == .open, "\(session.state)")
        check("its tree is connectors and plugins", session.schemas == ["connectors", "plugins"], "\(session.schemas)")

        app.runInDatabaseConsole(connection, #"CREATE orders-sink {"connector.class": "FileStreamSinkConnector", "topics": "orders", "connection.password": "hunter2"}"#)
        guard let editor = app.editor else { return check("the editor", false) }
        check("its console opens", await eventually(5) { editor.active?.sqlConsole?.connection?.id == connection.id })
        guard let console = editor.active?.sqlConsole else { return }
        check(
            "CREATE makes a connector", await eventually(10) { console.current?.result?.affected == 1 && fake.connector("orders-sink") != nil },
            "\(String(describing: console.current?.result)) \(console.current?.error ?? "")")
        await session.loadTables("connectors")
        check(
            "it is in the tree with its state", session.tables["connectors"]?.first { $0.name == "orders-sink" }?.detail == "sink · RUNNING · 1/1 tasks",
            "\(String(describing: session.tables["connectors"]))")
        let config = await ran(console, "CONFIG orders-sink")
        check(
            "CONFIG masks a secret", config?.rows.contains { $0[0] == "connection.password" && $0[1] == ConnectText.masked } == true,
            "\(String(describing: config?.rows))")

        var failing = fake.connector("orders-sink")!
        failing.tasks = ["FAILED"]
        failing.trace = "org.apache.kafka.connect.errors.DataException: bad record"
        fake.put("orders-sink", failing)
        let status = await ran(console, "STATUS orders-sink")
        check("STATUS shows a failed task's trace", status?.rows.last?[3]?.contains("DataException") == true, "\(String(describing: status?.rows))")
        _ = await ran(console, "RESTART orders-sink FAILED")
        check("RESTART … FAILED restarts it", fake.connector("orders-sink")?.tasks == ["RUNNING"])
        _ = await ran(console, "PAUSE orders-sink")
        check("PAUSE pauses it", fake.connector("orders-sink")?.state == "PAUSED")

        // UPDATE merges: asked with each key's old → new, then only those keys change.
        var configQuestion: WriteConfirmation?
        console.confirmWrite = { confirmation in
            configQuestion = confirmation
            return true
        }
        let updated = await ran(console, #"UPDATE orders-sink {"tasks.max": "2", "topics": null}"#)
        check(
            "UPDATE is asked with what changes, old → new",
            configQuestion?.detail.contains("tasks.max: (not set) → 2") == true
                && configQuestion?.detail.contains("topics: orders → (removed") == true
                && configQuestion?.detail.contains("hunter2") == false,
            configQuestion?.detail ?? "-")
        check(
            "UPDATE keeps the keys it wasn't given",
            updated?.affected == 1
                && fake.connector("orders-sink")?.config == ["connector.class": "FileStreamSinkConnector", "connection.password": "hunter2", "tasks.max": "2"],
            "\(String(describing: fake.connector("orders-sink")?.config)) \(console.current?.error ?? "")")
        _ = await ran(console, #"REPLACE orders-sink {"connector.class": "FileStreamSinkConnector", "topics": "orders", "connection.password": "hunter2"}"#)
        check(
            "REPLACE replaces the whole config",
            fake.connector("orders-sink")?.config == ["connector.class": "FileStreamSinkConnector", "topics": "orders", "connection.password": "hunter2"],
            "\(String(describing: fake.connector("orders-sink")?.config))")
        configQuestion = nil
        console.confirmWrite = { _ in false }
        _ = await ran(console, #"UPDATE orders-sink {"topics": "other"}"#)
        check("a declined UPDATE writes nothing", fake.connector("orders-sink")?.config["topics"] == "orders")

        // An agent: reads freely, a write refused unless allowed, then asked.
        func call(_ arguments: [String: Any]) async -> (text: String, isError: Bool) {
            let message: [String: Any] = ["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": "db_query", "arguments": arguments]]
            let answer = await BrowserMCP.handle(message, browser: { nil })
            if let error = answer?["error"] as? [String: Any] { return (error["message"] as? String ?? "", true) }
            let result = answer?["result"] as? [String: Any]
            return (((result?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? "", result?["isError"] as? Bool == true)
        }
        let read = await call(["connection": "Connect", "sql": "CONFIG orders-sink"])
        check("an agent reads a config, its secret masked", read.text.contains("connection.password") && !read.text.contains("hunter2"), read.text)
        let refused = await call(["connection": "Connect", "sql": "RESUME orders-sink"])
        check("an agent's RESUME is refused while agents only read", refused.isError && fake.connector("orders-sink")?.state == "PAUSED", refused.text)
        Settings.shared.set("database.agentWrites", .bool(true))
        var asked: [String] = []
        DatabaseMCP.askOverride = { statement in
            asked.append(statement)
            return true
        }
        let resumed = await call(["connection": "Connect", "sql": "RESUME orders-sink"])
        check("allowed, it is asked, then runs", asked == ["RESUME orders-sink"] && !resumed.isError && fake.connector("orders-sink")?.state == "RUNNING", resumed.text)
        let diffsBefore = fake.seen.filter { $0.method == "GET" && $0.path.hasSuffix("/config") }.count
        let agentUpdate = await call(["connection": "Connect", "sql": #"UPDATE orders-sink {"tasks.max": "4"}"#])
        check(
            "an agent's UPDATE is asked after its DIFF is read, and merges",
            !agentUpdate.isError && fake.seen.filter { $0.method == "GET" && $0.path.hasSuffix("/config") }.count >= diffsBefore + 2
                && fake.connector("orders-sink")?.config == [
                    "connector.class": "FileStreamSinkConnector", "topics": "orders", "connection.password": "hunter2", "tasks.max": "4",
                ],
            "\(agentUpdate.text) \(String(describing: fake.connector("orders-sink")?.config))")
        DatabaseMCP.askOverride = nil
        Settings.shared.set("database.agentWrites", nil)

        // The delete: its name typed; a wrong one deletes nothing.
        var question: WriteConfirmation?
        console.confirmNamed = { confirmation in
            question = confirmation
            return "orders"
        }
        console.run(["DELETE orders-sink"])
        check("DELETE asks for the connector's name", await eventually(5) { question?.typedName == "orders-sink" }, "\(String(describing: question?.typedName))")
        check("a wrong name deletes nothing", fake.connector("orders-sink") != nil)
        console.confirmNamed = { $0.typedName }
        let deleted = await ran(console, "DELETE orders-sink")
        check(
            "its name typed, it is deleted", deleted?.message == "Deleted connector orders-sink." && fake.connector("orders-sink") == nil,
            "\(String(describing: deleted)) \(console.current?.error ?? "")")

        // Read-only: a write refused before it is sent.
        var reading = connection
        reading.id = UUID()
        reading.name = "Connect (read-only)"
        reading.readOnly = true
        try? model.store.save(reading)
        console.use(reading)
        let sent = fake.seen.count
        console.run(["PAUSE anything"])
        check(
            "a read-only connection refuses a write", await eventually(5) { console.current?.error?.contains("only reads") == true },
            console.current?.error ?? "-")
        // Opening it reads GET /; nothing that writes goes.
        check("and sends nothing that writes", !fake.seen.dropFirst(sent).contains { $0.method != "GET" }, "\(fake.seen.dropFirst(sent))")
    }

    private func ksqlChecks(_ fake: FakeKafkaREST) async {
        var connection = DatabaseConnection(name: "ksqlDB", kind: .ksqldb)
        connection.host = "127.0.0.1"
        connection.port = Int(fake.port)
        connection.sslMode = .disable
        let model = DatabaseModel.shared
        try? model.store.save(connection)
        let session = model.session(connection)
        await session.open()
        check("a ksqlDB connection opens", session.state == .open, "\(session.state)")
        check("its tree is streams, tables, queries and topics", session.schemas == ["streams", "tables", "queries", "topics"], "\(session.schemas)")
        await session.loadTables("streams")
        await session.loadColumns("streams")
        check("a stream's columns are in the tree", session.columns(of: "ORDERS", in: "streams").map(\.name) == ["ID", "AMOUNT"])

        app.runInDatabaseConsole(connection, "SELECT * FROM TOTALS;")
        guard let editor = app.editor else { return check("the editor", false) }
        check("its console opens", await eventually(5) { editor.active?.sqlConsole?.connection?.id == connection.id })
        guard let console = editor.active?.sqlConsole else { return }
        check(
            "a pull query's rows", await eventually(10) { console.current?.result?.rows.count == 3 && console.current?.result?.columns == ["ID", "AMOUNT"] },
            "\(String(describing: console.current?.result)) \(console.current?.error ?? "")")

        // A push query runs until stopped; Stop closes it on the server.
        let closedBefore = fake.closedQueries
        console.run(["SELECT * FROM ORDERS EMIT CHANGES;"])
        check("a push query runs", await eventually(5) { console.isRunning })
        try? await Task.sleep(nanoseconds: 500_000_000)
        console.stop()
        check(
            "Stop ends it, said as ended with its connection",
            await eventually(3) { !console.isRunning && console.current?.error == DatabaseSession.stopped(.endedWithConnection) }, console.current?.error ?? "-")
        check("and its connection is closed", await eventually(5) { fake.closedQueries > closedBefore }, "\(fake.closedQueries)")

        console.confirm = { _, _ in true }
        let terminated = await ran(console, "TERMINATE CSAS_ORDERS_JSON_1;")
        check(
            "TERMINATE stops a query", terminated?.message == "Query terminated." && fake.runningQueries.isEmpty,
            "\(String(describing: terminated)) \(console.current?.error ?? "")")
    }
}
#endif
