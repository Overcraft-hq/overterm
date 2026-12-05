import Foundation
import NIOSSL
import XCTest

@testable import OvertermDatabase

/// Kafka's mTLS, SASL OAUTHBEARER and GSSAPI. The pure parts and the token
/// client always; with OVERTERM_DB_TESTS=1 and `Scripts/database-test-servers.sh
/// kafka`, the broker's mTLS listener on :59094 and its SASL one on :59093
/// (OAUTHBEARER with Kafka's unsecured tokens, GSSAPI in the realm OT.TEST,
/// its KDC on :58088) — the fixtures in `$TMPDIR/ot-kafka-auth`.
final class KafkaAuthTests: XCTestCase {
    private var auth: URL { URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("ot-kafka-auth") }

    // MARK: OAUTHBEARER

    func testTheClientCredentialsRequest() throws {
        let request = KafkaOAuth.request(URL(string: "https://login.example.com/token")!, clientID: "my app", secret: "s:e&cret", scope: "kafka read")
        XCTAssertEqual(request.httpMethod, "POST")
        XCTAssertEqual(request.value(forHTTPHeaderField: "Content-Type"), "application/x-www-form-urlencoded")
        // RFC 6749 2.3.1: each form-encoded, then Basic.
        XCTAssertEqual(request.value(forHTTPHeaderField: "Authorization"), "Basic " + Data("my+app:s%3Ae%26cret".utf8).base64EncodedString())
        XCTAssertEqual(String(decoding: request.httpBody ?? Data(), as: UTF8.self), "grant_type=client_credentials&scope=kafka+read")
        let bare = KafkaOAuth.request(URL(string: "https://login.example.com/token")!, clientID: "a", secret: "b", scope: "")
        XCTAssertEqual(String(decoding: bare.httpBody ?? Data(), as: UTF8.self), "grant_type=client_credentials")
    }

    func testTheTokensAnswerAndItsLife() throws {
        let now = Date(timeIntervalSince1970: 1_000_000)
        let token = try KafkaOAuth.read(Data(#"{"access_token":"abc.def.ghi","expires_in":3600,"token_type":"Bearer"}"#.utf8), status: 200, now: now)
        XCTAssertEqual(token.value, "abc.def.ghi")
        XCTAssertEqual(token.expires, now.addingTimeInterval(3600))
        XCTAssertEqual(token.refresh, now.addingTimeInterval(2880), "refreshed at 80 % of its life, as Kafka's client does")
        // A short token: never later than a minute before it ends.
        let short = try KafkaOAuth.read(Data(#"{"access_token":"t","expires_in":120}"#.utf8), status: 200, now: now)
        XCTAssertEqual(short.refresh, now.addingTimeInterval(60))
        // No expires_in: the JWT's own exp.
        let jwt = FakeOAuthServer.unsecuredJWT(subject: "svc", life: 900, now: now)
        XCTAssertEqual(try KafkaOAuth.read(Data(#"{"access_token":"\#(jwt)"}"#.utf8), status: 200, now: now).expires, now.addingTimeInterval(900))
        XCTAssertEqual(KafkaOAuth.expiry(jwt), now.addingTimeInterval(900))
        // Refusals in the token URL's words.
        XCTAssertThrowsError(
            try KafkaOAuth.read(Data(#"{"error":"invalid_client","error_description":"Bad secret"}"#.utf8), status: 401, now: now)
        ) { error in
            let said = error.localizedDescription
            XCTAssertTrue(said.contains("401") && said.contains("invalid_client: Bad secret") && said.contains("client ID or secret is wrong"), said)
        }
        XCTAssertThrowsError(try KafkaOAuth.read(Data(#"{"token_type":"Bearer"}"#.utf8), status: 200, now: now))
        XCTAssertThrowsError(try KafkaOAuth.read(Data(#"{"access_token":"a b"}"#.utf8), status: 200, now: now), "a token Kafka can't carry")
        XCTAssertThrowsError(try KafkaOAuth.read(Data(repeating: 32, count: 2 << 20), status: 200, now: now))
    }

    func testTheSASLMessage() {
        XCTAssertEqual(KafkaOAuth.initialResponse("tok"), Array("n,,\u{1}auth=Bearer tok\u{1}\u{1}".utf8))
        XCTAssertEqual(KafkaOAuth.refusal(Array(#"{"status":"invalid_token"}"#.utf8)), "the broker refused the token (invalid_token)")
        XCTAssertEqual(KafkaOAuth.refusal([1, 2, 3]), "the broker refused the token")
    }

    func testTokenURLs() {
        XCTAssertNil(KafkaOAuth.problem("https://login.example.com/oauth2/token"))
        XCTAssertNil(KafkaOAuth.problem("http://127.0.0.1:8080/token"), "http to this Mac")
        XCTAssertNotNil(KafkaOAuth.problem("http://login.example.com/token"), "the secret never goes in the clear")
        XCTAssertNotNil(KafkaOAuth.problem("https://id:secret@login.example.com/token"))
        XCTAssertNotNil(KafkaOAuth.problem("https://login.example.com/token#x"))
        XCTAssertNotNil(KafkaOAuth.problem(""))
        var connection = DatabaseConnection(name: "Kafka", kind: .kafka)
        connection.authSource = "OAUTHBEARER"
        XCTAssertNotNil(connection.problem, "a client ID")
        connection.user = "svc"
        XCTAssertNotNil(connection.problem, "a token URL")
        connection.tokenURL = "https://login.example.com/token"
        XCTAssertNil(connection.problem)
    }

    func testTheTokenIsFetchedOnceAndRefreshedBeforeItEnds() async throws {
        let server = FakeOAuthServer(clientID: "ot-client", secret: "s3cret", life: 600)
        try server.start()
        defer { server.stop() }
        var connection = DatabaseConnection(name: "Kafka", kind: .kafka)
        connection.authSource = "OAUTHBEARER"
        connection.user = "ot-client"
        connection.tokenURL = server.url
        connection.oauthScope = "kafka"
        let oauth = try XCTUnwrap(KafkaOAuth(connection, secret: "s3cret"))
        let first = try await oauth.current()
        let again = try await oauth.current()
        XCTAssertEqual(first, again)
        var fetches = await oauth.fetches
        XCTAssertEqual(fetches, 1, "kept while it is fresh")
        XCTAssertTrue(server.seen.first?.form.contains("scope=kafka") == true)
        _ = try await oauth.current(now: first.refresh.addingTimeInterval(1))
        fetches = await oauth.fetches
        XCTAssertEqual(fetches, 2, "fetched again once it is due")
        let wrong = try XCTUnwrap(KafkaOAuth(connection, secret: "nope"))
        do {
            _ = try await wrong.current()
            XCTFail("a wrong secret is refused")
        } catch {
            XCTAssertTrue(error.localizedDescription.contains("invalid_client"), error.localizedDescription)
        }
    }

    // MARK: SASL sessions

    func testASessionsLifetimeIsRead() throws {
        // v1: error, message, auth bytes, session_lifetime_ms.
        var body: [UInt8] = [0, 0, 0xFF, 0xFF, 0, 0, 0, 0]
        body += [0, 0, 0, 0, 0, 0, 0xEA, 0x60]
        XCTAssertEqual(try KafkaWire.saslSession(body, version: 1).lifetimeMs, 60_000)
        XCTAssertEqual(try KafkaWire.saslSession([0, 0, 0xFF, 0xFF, 0, 0, 0, 0], version: 0).lifetimeMs, 0)
    }

    // MARK: Kerberos

    func testKerberosNames() throws {
        XCTAssertEqual(KafkaKerberos.serviceName("", host: "broker-1.example.com"), "kafka@broker-1.example.com")
        XCTAssertEqual(KafkaKerberos.serviceName("kfk", host: "[::1]"), "kfk@::1")
        XCTAssertEqual(try KafkaKerberos.layerReply([0x07, 0x00, 0x10, 0x00]), [1, 0, 0, 0], "no security layer, no authorization id")
        XCTAssertThrowsError(try KafkaKerberos.layerReply([0x04, 0, 0, 0]), "only privacy offered")
        XCTAssertThrowsError(try KafkaKerberos.layerReply([1, 0]))
        var connection = DatabaseConnection(name: "Kafka", kind: .kafka)
        connection.authSource = "GSSAPI"
        XCTAssertNil(connection.problem, "the ticket is kinit's: nothing more is needed")
        connection.kerberosService = "kafka/host@REALM"
        XCTAssertNotNil(connection.problem)
    }

    func testKerberosWithoutATicketSaysKinit() async throws {
        let folder = try kerberosFolder(kdcPort: 1)
        defer { try? FileManager.default.removeItem(at: folder) }
        try await withKerberos(folder) {
            do {
                try await KafkaKerberos.authenticate(service: "kafka", host: "localhost", principal: "") { _ in
                    XCTFail("nothing is sent without a ticket")
                    return []
                }
                XCTFail("no ticket, no sign-in")
            } catch {
                XCTAssertTrue(error.localizedDescription.contains("kinit"), error.localizedDescription)
            }
        }
    }

    // MARK: mTLS

    func testClientIdentitiesLoad() throws {
        let folder = try certificates()
        defer { try? FileManager.default.removeItem(at: folder) }
        let chain = Array(try Data(contentsOf: folder.appendingPathComponent("client.crt")))
        let key = try String(contentsOf: folder.appendingPathComponent("client.key"), encoding: .utf8)
        let loaded = try XCTUnwrap(KafkaClientIdentity.load(.pem, stored: key, passphrase: "otpass", chainPEM: chain))
        XCTAssertEqual(loaded.chain.count, 1)
        XCTAssertThrowsError(try KafkaClientIdentity.load(.pem, stored: key, passphrase: "wrong", chainPEM: chain)) { error in
            XCTAssertTrue(error.localizedDescription.contains("passphrase"), error.localizedDescription)
        }
        XCTAssertThrowsError(try KafkaClientIdentity.load(.pem, stored: nil, passphrase: nil, chainPEM: chain)) { error in
            XCTAssertTrue(error.localizedDescription.contains("keychain"), error.localizedDescription)
        }
        let bundle = try KafkaClientIdentity.stored(try Data(contentsOf: folder.appendingPathComponent("client.p12")), format: .pkcs12)
        XCTAssertNotNil(try KafkaClientIdentity.load(.pkcs12, stored: bundle, passphrase: "otpass", chainPEM: nil))
        XCTAssertThrowsError(try KafkaClientIdentity.load(.pkcs12, stored: bundle, passphrase: "wrong", chainPEM: nil))
        XCTAssertNil(try KafkaClientIdentity.load(.none, stored: nil, passphrase: nil, chainPEM: nil))
        XCTAssertThrowsError(try KafkaClientIdentity.stored(Data("just a certificate".utf8), format: .pem), "a file with no private key")
    }

    @MainActor func testTheClientKeyStaysInTheKeychain() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("ot-kafka-key-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let secrets = MemoryDatabaseSecrets()
        let store = DatabaseStore(file: folder.appendingPathComponent("connections.json"), secrets: secrets)
        var connection = DatabaseConnection(name: "Kafka", kind: .kafka)
        connection.sslMode = .verifyFull
        connection.clientCertificate = .pem
        connection.clientCertificateFile = "~/certs/client.crt"
        connection.authSource = "OAUTHBEARER"
        connection.user = "svc"
        connection.tokenURL = "https://login.example.com/token"
        let key = "-----BEGIN ENCRYPTED PRIVATE KEY-----\nTOPSECRETKEY\n-----END ENCRYPTED PRIVATE KEY-----\n"
        try store.save(connection, password: "client-secret", secrets: [.clientKey: key, .clientPassphrase: "key-passphrase"])
        let file = try String(contentsOf: store.file, encoding: .utf8)
        XCTAssertTrue(file.contains("client.crt") && file.contains("login.example.com"))
        for secret in ["TOPSECRETKEY", "key-passphrase", "client-secret"] {
            XCTAssertFalse(file.contains(secret), "\(secret) is never written to disk")
        }
        let others = DatabaseSession.otherSecrets(connection, secrets)
        XCTAssertEqual(others[.clientKey], key)
        XCTAssertEqual(others[.clientPassphrase], "key-passphrase")
        let reread = try XCTUnwrap(DatabaseStore(file: store.file, secrets: secrets).connections.first)
        XCTAssertEqual(reread.clientCertificate, .pem)
        XCTAssertEqual(reread.tokenURL, "https://login.example.com/token")
        try store.delete(connection)
        XCTAssertNil(secrets.value(.clientKey, for: connection.id))
        XCTAssertNil(secrets.value(.clientPassphrase, for: connection.id))
        // A certificate needs TLS.
        connection.sslMode = .disable
        XCTAssertNotNil(connection.problem)
    }

    // MARK: A real broker

    private func brokerConnection(port: Int, host: String = "127.0.0.1") -> DatabaseConnection {
        var connection = DatabaseConnection(name: "Kafka", kind: .kafka)
        connection.host = host
        connection.port = port
        return connection
    }

    private func requireBroker() throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["OVERTERM_DB_TESTS"] == "1", "Scripts/database-test-servers.sh kafka, then OVERTERM_DB_TESTS=1")
        try XCTSkipUnless(FileManager.default.fileExists(atPath: auth.appendingPathComponent("ca.pem").path), "no fixtures in \(auth.path)")
    }

    func testMutualTLS() async throws {
        try requireBroker()
        var connection = brokerConnection(port: 59094)
        connection.sslMode = .verifyFull
        connection.caFile = auth.appendingPathComponent("ca.pem").path
        // None presented: the listener wants one.
        let without = KafkaDriver(connection, password: nil)
        do {
            try await without.connect()
            XCTFail("the mTLS listener refuses a client without a certificate")
        } catch {
            XCTAssertTrue(error.localizedDescription.contains("TLS"), error.localizedDescription)
        }
        await without.close()
        // PEM: the chain a file, the key (encrypted) in the keychain.
        connection.clientCertificate = .pem
        connection.clientCertificateFile = auth.appendingPathComponent("client.crt").path
        let key = try String(contentsOf: auth.appendingPathComponent("client.key"), encoding: .utf8)
        let pem = KafkaDriver(connection, password: nil, secrets: [.clientKey: key, .clientPassphrase: "otpass"])
        try await pem.connect()
        let schemas = try await pem.schemas()
        XCTAssertFalse(schemas.isEmpty)
        await pem.close()
        // PKCS#12: the bundle in the keychain.
        connection.clientCertificate = .pkcs12
        connection.clientCertificateFile = "client.p12"
        let bundle = try KafkaClientIdentity.stored(try Data(contentsOf: auth.appendingPathComponent("client.p12")), format: .pkcs12)
        let p12 = KafkaDriver(connection, password: nil, secrets: [.clientKey: bundle, .clientPassphrase: "otpass"])
        try await p12.connect()
        _ = try await p12.schemas()
        await p12.close()
    }

    func testOAuthBearer() async throws {
        try requireBroker()
        let server = FakeOAuthServer(clientID: "ot-client", secret: "s3cret", life: 3600)
        try server.start()
        defer { server.stop() }
        var connection = brokerConnection(port: 59093, host: "localhost")
        connection.authSource = "OAUTHBEARER"
        connection.user = "ot-client"
        connection.tokenURL = server.url
        let driver = KafkaDriver(connection, password: "s3cret")
        try await driver.connect()
        _ = try await driver.schemas()
        let fetches = await driver.oauth?.fetches
        XCTAssertEqual(fetches, 1, "one token for every broker connection while it is fresh")
        await driver.close()
        let wrong = KafkaDriver(connection, password: "nope")
        do {
            try await wrong.connect()
            XCTFail("a wrong secret never reaches the broker")
        } catch {
            XCTAssertTrue(error.localizedDescription.contains("token URL answered 401"), error.localizedDescription)
        }
    }

    func testKerberos() async throws {
        try requireBroker()
        let conf = auth.appendingPathComponent("krb5.conf")
        try XCTSkipUnless(FileManager.default.fileExists(atPath: conf.path), "no realm")
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("ot-krb5-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        try FileManager.default.copyItem(at: conf, to: folder.appendingPathComponent("krb5.conf"))
        try await withKerberos(folder) {
            try kinit(folder, principal: "ot@OT.TEST", password: "otpass")
            var connection = brokerConnection(port: 59093, host: "localhost")
            connection.authSource = "GSSAPI"
            let driver = KafkaDriver(connection, password: nil)
            try await driver.connect()
            _ = try await driver.schemas()
            await driver.close()
            // A principal named that has no ticket here.
            connection.user = "nobody@OT.TEST"
            do {
                try await KafkaDriver(connection, password: nil).connect()
                XCTFail("no ticket for that principal")
            } catch {
                XCTAssertTrue(error.localizedDescription.contains("Kerberos"), error.localizedDescription)
            }
        }
    }

    // MARK: Helpers

    /// A realm's files of the test's own: its krb5.conf and an empty
    /// file cache — nothing of this Mac's Kerberos is read or written.
    private func kerberosFolder(kdcPort: Int) throws -> URL {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("ot-krb5-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let conf = """
            [libdefaults]
             default_realm = OT.TEST
             dns_lookup_realm = false
             dns_lookup_kdc = false
            [realms]
             OT.TEST = {
              kdc = tcp/127.0.0.1:\(kdcPort)
             }
            """
        try conf.write(to: folder.appendingPathComponent("krb5.conf"), atomically: true, encoding: .utf8)
        return folder
    }

    private func withKerberos(_ folder: URL, _ body: () async throws -> Void) async throws {
        let names = ["KRB5_CONFIG", "KRB5CCNAME"]
        let saved = names.map { getenv($0).map { String(cString: $0) } }
        setenv("KRB5_CONFIG", folder.appendingPathComponent("krb5.conf").path, 1)
        setenv("KRB5CCNAME", "FILE:" + folder.appendingPathComponent("ccache").path, 1)
        defer {
            for (name, value) in zip(names, saved) {
                if let value { setenv(name, value, 1) } else { unsetenv(name) }
            }
        }
        try await body()
    }

    private func kinit(_ folder: URL, principal: String, password: String) throws {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/kinit")
        process.arguments = ["--password-file=STDIN", principal]
        var environment = ["PATH": "/usr/bin:/bin"]
        environment["KRB5_CONFIG"] = folder.appendingPathComponent("krb5.conf").path
        environment["KRB5CCNAME"] = "FILE:" + folder.appendingPathComponent("ccache").path
        process.environment = environment
        let input = Pipe()
        process.standardInput = input
        process.standardOutput = FileHandle.nullDevice
        try process.run()
        input.fileHandleForWriting.write(Data((password + "\n").utf8))
        try input.fileHandleForWriting.close()
        process.waitUntilExit()
        XCTAssertEqual(process.terminationStatus, 0, "kinit \(principal)")
    }

    /// A throwaway CA's client certificate, its key encrypted with
    /// `otpass` and as a PKCS#12 bundle with it — made by the system's
    /// openssl in a folder of the test's own.
    private func certificates() throws -> URL {
        let openssl = ["/opt/homebrew/bin/openssl", "/usr/local/bin/openssl", "/usr/bin/openssl"].first {
            FileManager.default.isExecutableFile(atPath: $0)
        }
        guard let openssl else { throw XCTSkip("no openssl") }
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("ot-kafka-certs-\(UUID().uuidString)")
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
            guard process.terminationStatus == 0 else { throw XCTSkip("openssl \(arguments.first ?? "") failed") }
        }
        try run(["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-subj", "/CN=ot test", "-keyout", "plain.key", "-out", "client.crt"])
        try run(["pkcs8", "-topk8", "-v2", "aes-256-cbc", "-in", "plain.key", "-passout", "pass:otpass", "-out", "client.key"])
        try run(["pkcs12", "-export", "-in", "client.crt", "-inkey", "plain.key", "-passout", "pass:otpass", "-out", "client.p12"])
        return folder
    }
}
