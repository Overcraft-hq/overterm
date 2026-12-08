import NIOSSL
import XCTest

@testable import OvertermAPI
@testable import OvertermCore
@testable import OvertermE2E

/// gRPC streams held open (API-G13) against the tests' own server: each
/// message sent and answered while the call stays open, the person's
/// half-close and cancel; the transcript bounded.
final class GRPCStreamTests: XCTestCase {
    private var server: E2EGRPCServer!
    private let registry = E2EGRPCServer.registry

    override func setUp() async throws {
        server = E2EGRPCServer()
        try await server.start()
    }

    override func tearDown() { server.stop() }

    private func chat(_ text: String) throws -> Data {
        try Protobuf.encode(["text": .string(text)], as: ".shop.v1.ChatMessage", registry: registry)
    }

    func testAnOpenBidiCallIsAnsweredMessageByMessage() async throws {
        let connection = try await GRPCConnection.connect(host: "127.0.0.1", port: server.port, tls: false)
        defer { connection.close() }
        let call = try await connection.open("/shop.v1.Orders/Chat")
        var events = call.events.makeAsyncIterator()
        call.send(try chat("hi"))
        guard case .headers = await events.next() else { return XCTFail("the headers first") }
        guard case .message(let first)? = await events.next() else { return XCTFail("an answer before the stream ends") }
        XCTAssertEqual(try Protobuf.decode(first, as: ".shop.v1.ChatMessage", registry: registry)["text"], "echo: hi")
        // Still open: the next message is sent only now, and answered.
        call.send(try chat("there"))
        guard case .message(let second)? = await events.next() else { return XCTFail("the second answer") }
        XCTAssertEqual(try Protobuf.decode(second, as: ".shop.v1.ChatMessage", registry: registry)["text"], "echo: there")
        call.finish()
        guard case .ended(let status, _, let trailers)? = await events.next() else { return XCTFail("the status after the half-close") }
        XCTAssertEqual(status, 0)
        XCTAssertTrue(trailers.contains { $0.name == "x-trailer" })
        let after = await events.next()
        XCTAssertNil(after, "nothing after the status")
    }

    func testAnOpenCallCanBeCancelled() async throws {
        let connection = try await GRPCConnection.connect(host: "127.0.0.1", port: server.port, tls: false)
        defer { connection.close() }
        let call = try await connection.open("/shop.v1.Orders/Chat")
        var events = call.events.makeAsyncIterator()
        call.send(try chat("hi"))
        _ = await events.next()
        _ = await events.next()
        call.cancel()
        guard case .failed(let why)? = await events.next() else { return XCTFail("cancelled") }
        XCTAssertEqual(why, "Cancelled.")
        // The connection still serves another call.
        let unary = try await connection.call(
            "/shop.v1.Orders/GetOrder", messages: [try Protobuf.encode(["id": "o1"], as: ".shop.v1.GetOrderRequest", registry: registry)])
        XCTAssertEqual(unary.status, 0)
    }

    @MainActor
    private func eventually(_ seconds: Double = 5, _ condition: () -> Bool) async -> Bool {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            if condition() { return true }
            try? await Task.sleep(for: .milliseconds(20))
        }
        return condition()
    }

    private func plan(_ method: String, _ messages: [JSONValue] = []) -> GRPCPlan {
        GRPCPlan(address: server.address, method: method, metadata: [], messages: messages)
    }

    @MainActor
    func testTheSessionSendsOneAtATimeAndFinishes() async throws {
        let session = GRPCStreamSession()
        session.start(plan("/shop.v1.Orders/Chat"), registry: registry)
        let opened = await eventually { session.canSend }
        XCTAssertTrue(opened, "\(session.state)")
        XCTAssertEqual(session.kind, "bidi-streaming")
        session.send(["text": "one"])
        let answered = await eventually { session.receivedCount == 1 }
        XCTAssertTrue(answered)
        XCTAssertTrue(session.transcript.contains { $0.kind == .received && $0.text.contains("echo: one") })
        XCTAssertTrue(session.isActive, "the call stays open after an answer")
        session.send(["nope": 1])
        XCTAssertTrue(session.transcript.last?.text.contains("Not sent") == true, "a mistake said, nothing sent")
        XCTAssertEqual(session.sentCount, 1)
        session.finish()
        XCTAssertFalse(session.canSend)
        let ended = await eventually { session.state == .ended("OK") }
        XCTAssertTrue(ended, "\(session.state)")
        XCTAssertEqual(session.status, 0)
        XCTAssertFalse(session.isActive)
    }

    @MainActor
    func testAClientStreamIsAnsweredOnceItFinishes() async throws {
        let session = GRPCStreamSession()
        session.start(plan("/shop.v1.Orders/UploadOrders"), registry: registry)
        let opened = await eventually { session.canSend }
        XCTAssertTrue(opened)
        session.send(["totalCents": "100"])
        session.send(["totalCents": "50"])
        try? await Task.sleep(for: .milliseconds(100))
        XCTAssertEqual(session.receivedCount, 0, "nothing before the half-close")
        session.finish()
        let ended = await eventually { session.state == .ended("OK") }
        XCTAssertTrue(ended)
        XCTAssertTrue(session.transcript.contains { $0.kind == .received && $0.text.contains("\"totalCents\" : \"150\"") }, "\(session.transcript.map(\.text))")
    }

    @MainActor
    func testAServerStreamTakesThePlansMessageAndCanBeCancelled() async throws {
        let session = GRPCStreamSession()
        session.start(plan("/shop.v1.Orders/ListOrders", [["limit": 3]]), registry: registry)
        let ended = await eventually { session.state == .ended("OK") }
        XCTAssertTrue(ended, "\(session.state)")
        XCTAssertEqual(session.receivedCount, 3)
        XCTAssertFalse(session.canSend, "a server stream takes no more messages")

        let open = GRPCStreamSession()
        open.start(plan("/shop.v1.Orders/Chat"), registry: registry)
        let ready = await eventually { open.canSend }
        XCTAssertTrue(ready)
        open.cancel()
        XCTAssertEqual(open.state, .ended("Cancelled"))
        try? await Task.sleep(for: .milliseconds(100))
        XCTAssertEqual(open.state, .ended("Cancelled"), "nothing late overwrites it")
    }

    @MainActor
    func testTheTranscriptIsBoundedAndSaysSo() async throws {
        let session = GRPCStreamSession()
        session.start(plan("/shop.v1.Orders/Chat"), registry: registry)
        let opened = await eventually { session.canSend }
        XCTAssertTrue(opened)
        for index in 0..<600 { session.send(["text": .string("m\(index)")]) }
        let answered = await eventually(10) { session.receivedCount == 600 }
        XCTAssertTrue(answered, "\(session.receivedCount)")
        XCTAssertEqual(session.transcript.count, GRPCStreamSession.limit)
        XCTAssertGreaterThan(session.dropped, 0)
        XCTAssertTrue(GRPCRequestView.droppedNote(session.dropped).contains("keeps the last 1000"))
        session.cancel()
    }

    @MainActor
    func testAnUnknownMethodIsSaid() async throws {
        let session = GRPCStreamSession()
        session.start(plan("/shop.v1.Orders/Nope"), registry: registry)
        let ended = await eventually {
            if case .ended(let why) = session.state { return why.contains("has no method") }
            return false
        }
        XCTAssertTrue(ended, "\(session.state)")
    }
}

/// mTLS for gRPC: bruno.json's `clientCertificates` read as Bruno keeps
/// them, the identity presented to a server that requires one — a
/// throwaway CA, server and client made by openssl in a folder of the
/// test's own, nothing of the keychain's or ~/'s.
final class GRPCClientCertificateTests: XCTestCase {
    private var folder: URL!

    override func setUpWithError() throws {
        folder = try Self.certificates()
    }

    override func tearDown() {
        if let folder { try? FileManager.default.removeItem(at: folder) }
    }

    private func certificate(_ name: String) throws -> [NIOSSLCertificate] {
        try NIOSSLCertificate.fromPEMFile(folder.appendingPathComponent(name).path)
    }

    private func server() async throws -> E2EGRPCServer { try await Self.server(in: folder) }

    private static func server(in folder: URL) async throws -> E2EGRPCServer {
        let server = E2EGRPCServer()
        server.tls = (
            try NIOSSLCertificate.fromPEMFile(folder.appendingPathComponent("server.crt").path),
            try NIOSSLPrivateKey(file: folder.appendingPathComponent("server.key").path, format: .pem),
            try NIOSSLCertificate.fromPEMFile(folder.appendingPathComponent("ca.crt").path)
        )
        try await server.start()
        return server
    }

    private let request = { try Protobuf.encode(["id": "o9"], as: ".shop.v1.GetOrderRequest", registry: E2EGRPCServer.registry) }

    func testBrunosListIsRead() {
        let read = BrunoClientCertificate.list([
            "enabled": true,
            "certs": [
                ["domain": "api.example.com", "type": "cert", "certFilePath": "certs/c.crt", "keyFilePath": "certs/c.key", "passphrase": "{{p}}"],
                ["domain": "*.internal:8443", "type": "pfx", "pfxFilePath": "certs/i.p12"],
                ["type": "cert"],
            ],
        ])
        XCTAssertEqual(read.count, 2, "one without a domain is no entry")
        XCTAssertEqual(read[0].keyFilePath, "certs/c.key")
        XCTAssertTrue(read[1].isPKCS12)
        XCTAssertEqual(BrunoClientCertificate.list(["enabled": false, "certs": [["domain": "a"]]]), [], "switched off")
        XCTAssertEqual(BrunoClientCertificate.list(nil), [])
    }

    func testADomainMatchesItsHostWhole() {
        let plain = BrunoClientCertificate(domain: "api.example.com", type: "cert")
        XCTAssertTrue(plain.matches(host: "api.example.com", port: 443))
        XCTAssertTrue(plain.matches(host: "API.example.com", port: 50051))
        XCTAssertFalse(plain.matches(host: "api.example.com.evil.org", port: 443), "the whole host, not a prefix")
        let wildcard = BrunoClientCertificate(domain: "*.example.com", type: "cert")
        XCTAssertTrue(wildcard.matches(host: "grpc.example.com", port: 443))
        XCTAssertFalse(wildcard.matches(host: "example.org", port: 443))
        let ported = BrunoClientCertificate(domain: "localhost:8443", type: "cert")
        XCTAssertTrue(ported.matches(host: "localhost", port: 8443))
        XCTAssertFalse(ported.matches(host: "localhost", port: 9443))
    }

    func testAServerThatRequiresOneRefusesACallWithout() async throws {
        let server = try await server()
        defer { server.stop() }
        let connection = try await GRPCConnection.connect(host: "127.0.0.1", port: server.port, tls: true, trustRoots: try certificate("ca.crt"))
        defer { connection.close() }
        do {
            let reply = try await connection.call("/shop.v1.Orders/GetOrder", messages: [try request()], timeout: 5)
            XCTAssertNotEqual(reply.status, 0, "answered without a client certificate")
        } catch {
            // Refused in the handshake: what a person sees is an error.
        }
    }

    func testPEMAndPKCS12AreBothPresented() async throws {
        let server = try await server()
        defer { server.stop() }
        let pem = GRPCClientIdentity.Source(
            domain: "127.0.0.1", certificate: folder.appendingPathComponent("client.crt"), key: folder.appendingPathComponent("client.key"),
            passphrase: "otpass")
        let bundle = GRPCClientIdentity.Source(domain: "127.0.0.1", bundle: folder.appendingPathComponent("client.p12"), passphrase: "otpass")
        for source in [pem, bundle] {
            let identity = try GRPCClientIdentity.load(source)
            let connection = try await GRPCConnection.connect(
                host: "127.0.0.1", port: server.port, tls: true, identity: identity, trustRoots: try certificate("ca.crt"))
            let reply = try await connection.call("/shop.v1.Orders/GetOrder", messages: [try request()], timeout: 5)
            connection.close()
            XCTAssertEqual(reply.status, 0, "\(source.summary): \(reply.statusMessage)")
        }
        // A wrong or missing passphrase is said plainly.
        var wrong = pem
        wrong.passphrase = "nope"
        XCTAssertThrowsError(try GRPCClientIdentity.load(wrong)) { XCTAssertTrue("\($0.localizedDescription)".contains("passphrase may be wrong")) }
        var missing = bundle
        missing.bundle = folder.appendingPathComponent("absent.p12")
        XCTAssertThrowsError(try GRPCClientIdentity.load(missing)) { XCTAssertTrue("\($0.localizedDescription)".contains("can't be read")) }
    }

    /// The request's plan finds bruno.json's entry for its host, its
    /// passphrase an environment's secret by `{{name}}`, and the call goes
    /// through — the one-shot path and the open stream alike.
    @MainActor
    func testThePlanTakesItFromBrunoJSON() async throws {
        let folder: URL = self.folder
        let server = try await Self.server(in: folder)
        defer { server.stop() }
        let root = folder.appendingPathComponent("collection", isDirectory: true)
        try FileManager.default.createDirectory(at: root.appendingPathComponent("certs"), withIntermediateDirectories: true)
        for name in ["client.crt", "client.key"] {
            try FileManager.default.copyItem(at: folder.appendingPathComponent(name), to: root.appendingPathComponent("certs/" + name))
        }
        let config = """
            {"version": "1", "name": "mTLS", "type": "collection",
             "clientCertificates": {"enabled": true, "certs": [
               {"domain": "elsewhere.example", "type": "pfx", "pfxFilePath": "x.p12", "passphrase": ""},
               {"domain": "127.0.0.1:\(server.port)", "type": "cert", "certFilePath": "certs/client.crt", "keyFilePath": "certs/client.key", "passphrase": "{{certPassphrase}}"}
             ]}}
            """
        try config.write(to: root.appendingPathComponent("bruno.json"), atomically: true, encoding: .utf8)
        let before = try Data(contentsOf: root.appendingPathComponent("bruno.json"))
        let collection = try XCTUnwrap(BrunoCollection.load(root))
        XCTAssertEqual(collection.clientCertificates.count, 2)
        var file = BruFile.newGRPCRequest(name: "Get", url: server.address, seq: 1)
        file.grpcMethod = "/shop.v1.Orders/GetOrder"
        file.grpcMessages = [.init(name: "message 1", content: #"{"id": "o9"}"#)]
        var context = APIRequestPlan.Context()
        context.variables.environment = ["certPassphrase": "otpass"]
        var plan = try GRPCPlan.make(file, context: context, collection: collection)
        let identity = try XCTUnwrap(plan.clientCertificate)
        XCTAssertEqual(identity.certificate?.lastPathComponent, "client.crt")
        XCTAssertEqual(identity.key?.path, root.appendingPathComponent("certs/client.key").standardizedFileURL.path, "relative to the collection")
        XCTAssertEqual(identity.passphrase, "otpass", "the secret filled in")
        plan.verifyTLS = false  // the server's certificate is the throwaway CA's
        let (result, _) = try await APIWorkspace.callGRPC(plan, registry: E2EGRPCServer.registry, timeout: 5)
        XCTAssertEqual(result.status, 0, result.statusMessage)

        let session = GRPCStreamSession()
        var chat = plan
        chat.method = "/shop.v1.Orders/Chat"
        session.start(chat, registry: E2EGRPCServer.registry)
        let deadline = Date().addingTimeInterval(5)
        while !session.canSend, Date() < deadline { try await Task.sleep(for: .milliseconds(20)) }
        XCTAssertTrue(session.canSend, "\(session.state)")
        session.cancel()

        // A passphrase not defined is said, never tried.
        var unfilled = try GRPCPlan.make(file, context: APIRequestPlan.Context(), collection: collection)
        unfilled.verifyTLS = false
        do {
            _ = try await APIWorkspace.callGRPC(unfilled, registry: E2EGRPCServer.registry, timeout: 5)
            XCTFail("no passphrase")
        } catch {
            XCTAssertTrue(error.localizedDescription.contains("isn't defined"), error.localizedDescription)
            XCTAssertFalse(error.localizedDescription.contains("otpass"))
        }
        // Plain gRPC presents none, and bruno.json was only read.
        var plainFile = file
        plainFile.grpcURL = "grpc://127.0.0.1:\(server.port)"
        XCTAssertNil(try GRPCPlan.make(plainFile, context: context, collection: collection).clientCertificate)
        XCTAssertEqual(try Data(contentsOf: root.appendingPathComponent("bruno.json")), before)
    }

    /// A CA, a server certificate for 127.0.0.1 and a client's signed by
    /// it, the client's key encrypted with `otpass` and as a PKCS#12
    /// bundle — made by openssl in a folder of the test's own.
    private static func certificates() throws -> URL {
        let openssl = ["/opt/homebrew/bin/openssl", "/usr/local/bin/openssl", "/usr/bin/openssl"].first {
            FileManager.default.isExecutableFile(atPath: $0)
        }
        guard let openssl else { throw XCTSkip("no openssl") }
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("ot-grpc-certs-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        func run(_ arguments: [String]) throws {
            let process = Process()
            process.executableURL = URL(fileURLWithPath: openssl)
            process.arguments = arguments
            process.currentDirectoryURL = folder
            process.standardOutput = FileHandle.nullDevice
            process.standardError = FileHandle.nullDevice
            try process.run()
            process.waitUntilExit()
            guard process.terminationStatus == 0 else { throw XCTSkip("openssl \(arguments.prefix(2).joined(separator: " ")) failed") }
        }
        try "subjectAltName=IP:127.0.0.1\n".write(to: folder.appendingPathComponent("server.ext"), atomically: true, encoding: .utf8)
        try run(["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-subj", "/CN=ot test CA", "-keyout", "ca.key", "-out", "ca.crt"])
        try run(["req", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=127.0.0.1", "-keyout", "server.key", "-out", "server.csr"])
        try run([
            "x509", "-req", "-in", "server.csr", "-CA", "ca.crt", "-CAkey", "ca.key", "-CAcreateserial", "-days", "2", "-extfile", "server.ext", "-out",
            "server.crt",
        ])
        try run(["req", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=ot client", "-keyout", "plain.key", "-out", "client.csr"])
        try run(["x509", "-req", "-in", "client.csr", "-CA", "ca.crt", "-CAkey", "ca.key", "-CAcreateserial", "-days", "2", "-out", "client.crt"])
        try run(["pkcs8", "-topk8", "-v2", "aes-256-cbc", "-in", "plain.key", "-passout", "pass:otpass", "-out", "client.key"])
        try run(["pkcs12", "-export", "-in", "client.crt", "-inkey", "plain.key", "-passout", "pass:otpass", "-out", "client.p12"])
        return folder
    }
}
