#if E2E
import AppKit

/// Kafka in the database client, when Scripts/database-test-servers.sh
/// kafka has a broker on :59092: a message published from the console, the
/// topic in the tree, PEEK showing it, the group list read. Skipped, said,
/// without one. The database scenario's last part.
extension E2ERunner {
    func kafkaChecks() async {
        var connection = DatabaseConnection(name: "Kafka", kind: .kafka)
        connection.host = "127.0.0.1"
        connection.port = 59092
        connection.sslMode = .disable
        let probe = KafkaDriver(connection, password: nil)
        do {
            try await probe.connect()
            // A Kafka 4 broker is spoken to in the flexible versions (KAFKA-1).
            let fetch = await probe.spoken(.fetch)
            check("Fetch is asked in a flexible version", fetch.map { KafkaWire.API.fetch.isFlexible($0) } == true, "\(String(describing: fetch))")
            await probe.close()
        } catch {
            print("E2E SKIP database's Kafka part: nothing on :59092 — Scripts/database-test-servers.sh kafka starts it")
            return
        }
        let topic = "ot.e2e.\(UUID().uuidString.prefix(8).lowercased())"
        let model = DatabaseModel.shared
        try? model.store.save(connection)
        let session = model.session(connection)
        await session.open()
        check("a Kafka connection opens", session.state == .open, "\(session.state)")
        check("its tree is topics and groups", session.schemas == [KafkaText.topicsSchema, KafkaText.groupsSchema], "\(session.schemas)")

        app.runInDatabaseConsole(connection, "PUBLISH \(topic) KEY order-1 {\"id\": 1}")
        guard let editor = app.editor else { return check("the editor", false) }
        check("its console opens", await eventually(5) { editor.active?.sqlConsole?.connection?.id == connection.id })
        guard let console = editor.active?.sqlConsole else { return }
        check(
            "a message is published", await eventually(10) { console.current?.result?.affected == 1 },
            "\(String(describing: console.current?.result)) \(console.current?.error ?? "")")
        await session.loadTables(KafkaText.topicsSchema)
        check("the topic is in the tree", session.tables[KafkaText.topicsSchema]?.contains { $0.name == topic } == true)
        console.run(["PEEK \(topic) 5"])
        check(
            "PEEK reads it back, its key and value",
            await eventually(10) { console.current?.result?.rows.first.map { $0[3] == "order-1" && $0[4] == "{\"id\": 1}" } == true },
            "\(String(describing: console.current?.result?.rows)) \(console.current?.error ?? "")")
        await topicChecks(console, session: session)
        await offsetChecks(console, connection: connection)
        await session.close()
    }

    /// KAFKA-3: an empty group's offsets reset — asked with each
    /// partition's old → new first; declined, nothing moves.
    private func offsetChecks(_ console: SQLConsole, connection: DatabaseConnection) async {
        let topic = "ot.e2e.reset.\(UUID().uuidString.prefix(8).lowercased())"
        let group = "ot.e2e.group.\(UUID().uuidString.prefix(8).lowercased())"
        let probe = KafkaDriver(connection, password: nil)
        defer { Task { await probe.close() } }
        do {
            _ = try await probe.execute("CREATE TOPIC \(topic) PARTITIONS 1", limit: 1)
            for i in 0..<3 { _ = try await probe.execute("PUBLISH \(topic) m\(i)", limit: 1) }
            // An admin's commit makes the group, empty, at 0.
            _ = try await probe.commitOffsets(group, [topic: [0: 0]])
        } catch {
            return check("a group to reset", false, error.localizedDescription)
        }
        func committed() async -> Int64? { (try? await probe.committed(group))?[topic]?[0] }
        var asked: WriteConfirmation?
        console.confirmWrite = { confirmation in
            asked = confirmation
            return false
        }
        console.run(["RESET OFFSETS \(group) TO LATEST EXECUTE"])
        check("RESET OFFSETS asks with each partition's old → new", await eventually(10) { asked?.detail.contains("\(topic)[0]: 0 → 3") == true }, "\(asked?.detail ?? "not asked")")
        _ = await eventually(5) { !console.isRunning }
        let declined = await committed()
        check("declined, nothing moves", declined == 0, "\(String(describing: declined))")
        console.confirmWrite = { _ in true }
        let reset = "RESET OFFSETS \(group) TO LATEST EXECUTE"
        console.run([reset])
        check(
            "confirmed, the group's offsets move", await eventually(10) { console.current?.sql == reset && console.current?.result?.affected == 1 },
            "\(String(describing: console.current?.result?.message)) \(console.current?.error ?? "")")
        let moved = await committed()
        check("to where the question said", moved == 3, "\(String(describing: moved))")
        _ = try? await probe.execute("DELETE TOPIC \(topic)", limit: 1)
    }

    /// KAFKA-2: a topic made, its configs shown and changed, then deleted —
    /// only once its name is typed in the question.
    private func topicChecks(_ console: SQLConsole, session: DatabaseSession) async {
        let topic = "ot.e2e.admin.\(UUID().uuidString.prefix(8).lowercased())"
        func ran(_ statement: String) async -> QueryResult? {
            console.run([statement])
            _ = await eventually(10) { !console.isRunning && console.current?.sql == statement && console.current?.running == false }
            return console.current?.sql == statement ? console.current?.result : nil
        }
        let made = await ran("CREATE TOPIC \(topic) PARTITIONS 2 CONFIG retention.ms=86400000")
        check("CREATE TOPIC makes it", made?.message?.hasPrefix("Created topic \(topic): 2 partitions") == true, "\(String(describing: made)) \(console.current?.error ?? "")")
        let configs = await ran("CONFIGS \(topic)")
        check("CONFIGS shows what is set on it first", configs?.rows.first?.prefix(3) == ["retention.ms", "86400000", "set on the topic"], "\(String(describing: configs?.rows.first))")
        let altered = await ran("ALTER TOPIC \(topic) SET retention.ms=3600000")
        check("ALTER TOPIC changes a config", altered?.affected == 1, "\(String(describing: altered)) \(console.current?.error ?? "")")

        // The delete: asked with the topic's name to type; a wrong name deletes nothing.
        var asked: WriteConfirmation?
        console.confirmNamed = { confirmation in
            asked = confirmation
            return "not-\(topic)"
        }
        console.run(["DELETE TOPIC \(topic)"])
        check("DELETE TOPIC asks for the topic's name", await eventually(5) { asked?.typedName == topic }, "\(String(describing: asked?.typedName))")
        await session.loadTables(KafkaText.topicsSchema)
        check("a wrong name deletes nothing", session.tables[KafkaText.topicsSchema]?.contains { $0.name == topic } == true)
        console.confirmNamed = { $0.typedName }
        let deleted = await ran("DELETE TOPIC \(topic)")
        check("its name typed, it is deleted", deleted?.message == "Deleted topic \(topic).", "\(String(describing: deleted)) \(console.current?.error ?? "")")
        check(
            "the tree no longer lists it",
            await eventuallyAsync(5) {
                await session.loadTables(KafkaText.topicsSchema)
                return session.tables[KafkaText.topicsSchema]?.contains { $0.name == topic } == false
            })
    }
}
#endif
