#if E2E
import AppKit

/// Kafka in the database client, when Scripts/database-test-servers.sh
/// kafka has a broker on :59092: a message published from the console, the
/// topic in the tree, PEEK showing it, the group list read. Skipped, said,
/// without one. The database scenario's last part.
extension E2ERunner {
    func kafkaChecks() async {
        let registry = FakeSchemaRegistry()
        do { try registry.start() } catch { return check("a fake Schema Registry", false, "\(error)") }
        defer { registry.stop() }
        // KAFKA-4: an Avro value framed as Confluent's serializer writes it.
        registry.add(7, .init(text: #"{"type": "record", "name": "Order", "fields": [{"name": "id", "type": "long"}, {"name": "sku", "type": "string"}]}"#))
        let avro: [UInt8] = [0, 0, 0, 0, 7, 0x54] + [6] + Array("A-1".utf8)  // id 42, sku "A-1"
        await kafkaSchemaChecks(registry, avro)
        await kafkaAuthChecks()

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
        await tailChecks(console, editor: editor, topic: topic, connection: connection)
        await topicChecks(console, session: session)
        await offsetChecks(console, connection: connection)

        // KAFKA-4 with a broker: a framed value PEEK shows as JSON, its schema said.
        var withRegistry = connection
        withRegistry.id = UUID()
        withRegistry.name = "Kafka with registry"
        withRegistry.schemaRegistry = registry.url
        let writer = KafkaDriver(withRegistry, password: nil)
        let framedTopic = topic + ".avro"
        _ = try? await writer.produce(framedTopic, partition: 0, key: nil, value: avro)
        await writer.close()
        try? model.store.save(withRegistry)
        app.runInDatabaseConsole(withRegistry, "PEEK \(framedTopic) 5")
        check(
            "PEEK shows a registry-framed Avro value as JSON",
            await eventually(10) {
                guard let console = editor.active?.sqlConsole, console.connection?.id == withRegistry.id, let row = console.current?.result?.rows.first
                else { return false }
                return row[4] == #"{"id":42,"sku":"A-1"}"# && row[6] == "Avro #7"
            }, "\(String(describing: editor.active?.sqlConsole?.current?.result?.rows)) \(editor.active?.sqlConsole?.current?.error ?? "")")
        await model.session(withRegistry).close()
        await session.close()
    }

    /// KAFKA-5: OAUTHBEARER's token from a fake token URL, kept and asked
    /// once; the form's rules for the new ways in. With the broker's SASL
    /// listener on :59093, a connection signs in with that token through
    /// the database model, its secret in the store's keychain.
    private func kafkaAuthChecks() async {
        let tokens = FakeOAuthServer(clientID: "ot-client", secret: "s3cret", life: 3600)
        do { try tokens.start() } catch { return check("a fake token URL", false, "\(error)") }
        defer { tokens.stop() }
        var connection = DatabaseConnection(name: "Kafka OAuth", kind: .kafka)
        connection.host = "localhost"
        connection.port = 59093
        connection.sslMode = .disable
        connection.authSource = "OAUTHBEARER"
        connection.user = "ot-client"
        check("OAUTHBEARER asks for its token URL", connection.problem?.contains("token URL") == true, connection.problem ?? "")
        connection.tokenURL = "http://login.example.com/token"
        check("a token URL in the clear is refused", connection.problem?.contains("https") == true, connection.problem ?? "")
        connection.tokenURL = tokens.url
        check("OAUTHBEARER's connection is complete", connection.problem == nil, connection.problem ?? "")
        var certificate = connection
        certificate.clientCertificate = .pkcs12
        check("a client certificate needs TLS", certificate.problem?.contains("TLS") == true, certificate.problem ?? "")
        if let oauth = KafkaOAuth(connection, secret: "s3cret") {
            let first = try? await oauth.current()
            let second = try? await oauth.current()
            let fetches = await oauth.fetches
            check("a token is fetched once and kept", first != nil && first == second && fetches == 1, "\(fetches)")
        } else {
            check("a token client", false)
        }
        let probe = KafkaDriver(connection, password: "s3cret")
        do {
            try await probe.connect()
            await probe.close()
        } catch {
            print("E2E SKIP Kafka's OAUTHBEARER sign-in: \(error.localizedDescription) — Scripts/database-test-servers.sh kafka starts its listener")
            return
        }
        let model = DatabaseModel.shared
        try? model.store.save(connection, password: "s3cret")
        let session = model.session(connection)
        await session.open()
        check("a Kafka connection signs in with OAUTHBEARER", session.state == .open, "\(session.state)")
        await session.close()
    }

    /// Without a broker: the driver's PEEK rows from framed values, through
    /// the fake registry — decoded, plain text untouched, an unknown id said.
    private func kafkaSchemaChecks(_ registry: FakeSchemaRegistry, _ avro: [UInt8]) async {
        var connection = DatabaseConnection(name: "Kafka registry", kind: .kafka)
        connection.schemaRegistry = registry.url
        check("a registry address is taken", connection.problem == nil, connection.problem ?? "")
        let driver = KafkaDriver(connection, password: nil)
        let result = await driver.rows(for: [
            KafkaWire.Message(offset: 0, timestamp: 0, key: nil, value: avro, valueSize: avro.count),
            KafkaWire.Message(offset: 1, timestamp: 0, key: nil, value: Array("plain".utf8), valueSize: 5),
            KafkaWire.Message(offset: 2, timestamp: 0, key: nil, value: [0, 0, 0, 0, 9, 1], valueSize: 6),
        ])
        check("the grid gains a schema column", result.columns.last == "schema", "\(result.columns)")
        check("an Avro value reads as JSON", result.rows.first?[4] == #"{"id":42,"sku":"A-1"}"#, "\(result.rows)")
        check("plain text is left as it was", result.rows.count > 1 && result.rows[1][4] == "plain" && result.rows[1][6] == nil, "\(result.rows)")
        check(
            "an id the registry doesn't have is shown as bytes and said",
            result.rows.count > 2 && result.rows[2][4]?.hasPrefix("0x") == true && result.message?.contains("Schema 9") == true,
            "\(result.rows) \(result.message ?? "")")
    }

    /// KAFKA-7: TAIL follows the topic in the console's tab — a record
    /// published after it starts comes in, filtered by the pane's filter,
    /// no group made; another tab picked hides it and stops the stream, and
    /// shown again what came meanwhile comes once; closing its tab stops it.
    private func tailChecks(_ console: SQLConsole, editor: EditorViewController, topic: String, connection: DatabaseConnection) async {
        console.run(["TAIL \(topic)"])
        check("TAIL opens a live tab", await eventually(10) { console.current?.tail != nil }, "\(console.current?.error ?? "")")
        guard let tail = console.current?.tail, let tailRun = console.current else { return }
        check("the tab follows while it shows", await eventually(10) { tail.reading == .following && tail.feed.following }, "\(tail.reading)")
        Self.accessibilityTree(true)
        check(
            "its header says the topic, read as no group",
            await eventually(5) { Self.accessibilityElementTexts(editor.view).contains { $0.contains(topic) && $0.contains("no consumer group") } },
            Self.accessibilityElementTexts(editor.view).filter { $0.contains(topic) }.joined(separator: " / "))
        Self.accessibilityTree(false)
        let writer = KafkaDriver(connection, password: nil)
        _ = try? await writer.produce(topic, partition: 0, key: Array("order-2".utf8), value: Array("{\"id\": 2}".utf8))
        check(
            "a record published after it starts comes in",
            await eventually(10) { tail.feed.lines.map(\.message) == ["{\"id\": 2}"] }, "\(tail.feed.lines.map(\.plain))")
        check("the filter finds it by its key", tail.feed.lines.filter(LogFilter(text: "order-2").matches).count == 1)
        check("no consumer group was made", (try? await writer.groupList())?.contains { $0.id.contains(topic) } == false)

        // Another tab picked: the stream stops; shown again, what came meanwhile comes once.
        console.run(["DESCRIBE \(topic)"])
        check("another tab picked stops it", await eventually(10) { console.current?.sql == "DESCRIBE \(topic)" && !tail.feed.following })
        _ = try? await writer.produce(topic, partition: 0, key: nil, value: Array("while hidden".utf8))
        console.selected = tailRun.id
        check(
            "shown again, it goes on from its last offset",
            await eventually(10) { tail.feed.lines.contains { $0.message == "while hidden" } } && tail.feed.lines.count == 2,
            "\(tail.feed.lines.map(\.plain))")
        console.close(tailRun)
        check("closing its tab stops it", await eventually(5) { !tail.feed.following && !tail.isShown })
        await writer.close()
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
