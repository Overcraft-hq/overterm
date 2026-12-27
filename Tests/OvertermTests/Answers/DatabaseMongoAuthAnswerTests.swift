import XCTest

@testable import OvertermCore

/// MongoDB's sign-in as pure parts, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): connection strings, SCRAM's messages with fixed
/// nonces, SASLprep, and what an srv lookup's records say.
final class DatabaseMongoAuthAnswerTests: XCTestCase {
    private func orNull(_ text: String?) -> Any { text.map { $0 as Any } ?? NSNull() }

    func testURLs() {
        let urls = [
            "mongodb://localhost", "mongodb://u:p%40ss@h1:27017,h2:27018/db?replicaSet=rs&authSource=admin", "MONGODB+SRV://cluster0.example.mongodb.net/?retryWrites=true",
            "mongodb+srv://a.example.com:27017", "mongodb+srv://a.example.com,b.example.com", "mongodb://user@host/", "mongodb://us%er:pa:ss@h", "mongodb://a@b@host/x",
            "mongodb://", "mongodb:// , ", "http://host", "  mongodb://[::1]:27017/?tls=TRUE&tlsCAFile=%2Fca.pem  ", "mongodb://h/?ssl=false;sslCA=/x&tlsInsecure=true",
            "mongodb://h/?=x&a==b&c=&&d", "mongodb://h/d%2Fb?x", "mongodb+srv://c.example.com/?tls=false&tlsAllowInvalidHostnames=TRUE", "mongodb://h?authSource=",
            "mongodb://h:+5", "mongodb://h:x",
        ]
        SharedAnswers.check(
            "database", "mongo-urls",
            urls.map { text in
                guard let url = MongoURL(text) else { return SharedAnswers.Case(["text": text], NSNull()) }
                return SharedAnswers.Case(
                    ["text": text],
                    [
                        "srv": url.srv, "hosts": url.hosts, "user": url.user, "password": orNull(url.password), "database": url.database, "options": url.options,
                        "tls": url.tls, "insecure": url.insecure, "authSource": url.authSource, "caFile": url.caFile,
                    ])
            })
        let hosts = ["h", "h:1", "h:", ":1", "[::1]", "[::1]:27017", "[::1]x", "[::1:5", "a:b:c", "h:-1", "h:99999999999999999999"]
        SharedAnswers.check(
            "database", "mongo-host-ports",
            hosts.map { text in
                let (host, port) = MongoURL.split(text)
                return SharedAnswers.Case(["text": text], ["host": host, "port": port.map { $0 as Any } ?? NSNull()])
            })
    }

    func testSCRAM() throws {
        struct Run {
            let mechanism: MongoSCRAM.Mechanism
            let user: String
            let password: String
            let raw: Bool
            let nonce: String
            let serverFirst: String
        }
        let runs = [
            // RFC 5802's and RFC 7677's own examples.
            Run(
                mechanism: .sha1, user: "user", password: "pencil", raw: true, nonce: "fyko+d2lbbFgONRv9qkxdawL", serverFirst: "r=fyko+d2lbbFgONRv9qkxdawL3rfcNHYJY1ZVvWVs7j,s=QSXCR+Q6sek8bf92,i=4096"),
            Run(
                mechanism: .sha256, user: "user", password: "pencil", raw: true, nonce: "rOprNGfwEbeRWgbNEkqO",
                serverFirst: "r=rOprNGfwEbeRWgbNEkqO%hvYDpWUa2RaTCAfuxFIlj)hNlF$k0,s=W22ZaJ0SNY7soEsUEjb6gQ==,i=4096"),
            Run(mechanism: .sha1, user: "mongo,u=ser", password: "pw", raw: false, nonce: "abc", serverFirst: "r=abcdef,s=c2FsdA==,i=4096"),
            Run(mechanism: .sha256, user: "u", password: "p\u{A0}ä\u{00AD}ﬁ", raw: false, nonce: "n", serverFirst: "r=nX,s=c2FsdA==,i=10000"),
            Run(mechanism: .sha512, user: "kafka", password: "secret", raw: false, nonce: "k", serverFirst: "r=kk,s=c2FsdA==,i=4096,x=extra"),
            Run(mechanism: .sha256, user: "u", password: "p", raw: false, nonce: "n", serverFirst: "r=nX,s=c2FsdA==,i=1000"),
            Run(mechanism: .sha256, user: "u", password: "p", raw: false, nonce: "n", serverFirst: "r=other,s=c2FsdA==,i=4096"),
            Run(mechanism: .sha256, user: "u", password: "p", raw: false, nonce: "n", serverFirst: "r=nX,s=c2FsdA,i=4096"),
            Run(mechanism: .sha256, user: "u", password: "p", raw: false, nonce: "n", serverFirst: "r=nX,s=c2FsdA==,i=zero"),
            Run(mechanism: .sha256, user: "u", password: "p", raw: false, nonce: "n", serverFirst: "garbage"),
            Run(mechanism: .sha256, user: "u", password: "p", raw: false, nonce: "n", serverFirst: "r=nX,,s=,i=4096"),
        ]
        SharedAnswers.check(
            "database", "mongo-scram",
            runs.map { run in
                let scram =
                    run.raw
                    ? MongoSCRAM(mechanism: run.mechanism, user: run.user, rawSecret: run.password, nonce: run.nonce)
                    : MongoSCRAM(mechanism: run.mechanism, user: run.user, password: run.password, nonce: run.nonce)
                var answer: [String: Any] = ["first": scram.clientFirst, "secret": scram.secret]
                do {
                    let (message, signature) = try scram.clientFinal(serverFirst: run.serverFirst)
                    answer["final"] = message
                    answer["signature"] = signature.base64EncodedString()
                } catch {
                    answer["error"] = error.localizedDescription
                }
                return SharedAnswers.Case(
                    [
                        "mechanism": run.mechanism.rawValue, "user": run.user, "password": run.password, "raw": run.raw, "nonce": run.nonce,
                        "serverFirst": run.serverFirst,
                    ], answer)
            })
        let expected = Data("signature".utf8)
        let finals = ["v=c2lnbmF0dXJl", "v=c2lnbmF0dXJl,x=1", "v=b3RoZXI=", "e=invalid-proof", "v=", "nothing", "v=c2lnbmF0dXJl==="]
        SharedAnswers.check(
            "database", "mongo-scram-verify",
            finals.map { text in
                let answer: String
                do {
                    try MongoSCRAM.verify(serverFinal: text, expected: expected)
                    answer = "ok"
                } catch {
                    answer = error.localizedDescription
                }
                return SharedAnswers.Case(["serverFinal": text], answer)
            })
        let passwords = ["plain", "I\u{AD}X", "\u{2168}", "a\u{2003}b", "ﬁ\u{FE0F}", "e\u{301}", "\u{FEFF}", "\u{3000}x"]
        SharedAnswers.check("database", "mongo-saslprep", passwords.map { SharedAnswers.Case(["password": $0], MongoSCRAM.saslPrep($0)) })
    }

    func testSRV() {
        let pairs: [(String, String)] = [
            ("a.example.com", "cluster0.example.com"), ("a.EXAMPLE.com", "cluster0.example.com."), ("example.com", "cluster0.example.com"),
            ("evil.com", "cluster0.example.com"), ("a.b.example.com", "x..example.com"), ("x", "x"),
        ]
        SharedAnswers.check(
            "database", "mongo-srv-domains",
            pairs.map { SharedAnswers.Case(["host": $0.0, "name": $0.1], MongoSRV.sharesDomain($0.0, with: $0.1)) })
        let targets: [[UInt8]] = [
            [0, 0, 0, 0, 0x69, 0x89, 3, 0x61, 0x62, 0x63, 7, 0x65, 0x78, 0x61, 0x6D, 0x70, 0x6C, 0x65, 3, 0x63, 0x6F, 0x6D, 0], [0, 0, 0, 0, 0, 1, 1, 0x61],
            [0, 0, 0, 0, 0, 1, 0, 0], [0, 0, 0, 0, 0, 1, 5, 0x61], [0, 0, 0, 0, 0, 1, 64, 0x61], [0, 0, 0, 0, 0, 1, 2], [0, 0, 0, 0, 0, 1, 1, 0xFF, 0],
        ]
        SharedAnswers.check(
            "database", "mongo-srv-targets",
            targets.map { bytes in
                let found = MongoSRV.target(Data(bytes))
                return SharedAnswers.Case(["rdata": bytes.map(Int.init)], found.map { ["host": $0.host, "port": $0.port] as Any } ?? NSNull())
            })
        let texts: [[UInt8]] = [[3, 0x61, 0x3D, 0x62, 0], [2, 0x61], [], [1, 0xC3, 2, 0x6F, 0x6B]]
        SharedAnswers.check(
            "database", "mongo-srv-strings", texts.map { SharedAnswers.Case(["rdata": $0.map(Int.init)], MongoSRV.strings(Data($0))) })
    }
}
