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
}
#endif
