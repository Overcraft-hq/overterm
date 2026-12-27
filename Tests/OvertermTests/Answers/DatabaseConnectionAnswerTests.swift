import XCTest

@testable import OvertermDatabase

/// `connections.json` as the Swift app reads and writes it, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): each entry read field by field,
/// and the file written again.
@MainActor
final class DatabaseConnectionAnswerTests: XCTestCase {
    static let id = "0F8B1E3A-6C2D-4B5E-9A7F-1D2C3B4A5E6F"
    static let other = "5a6b7c8d-1e2f-4a3b-8c9d-0e1f2a3b4c5d"

    /// Entries: whole, from older versions, hand-edited, from newer ones.
    static let entries: [String] = [
        #"{"id":"\#(id)","name":"Shop","kind":"postgres"}"#,
        #"{"id":"\#(id)","name":"Shop","kind":"postgres","host":"db.example.com","port":5433,"user":"app","database":"shop","sslMode":"verify-full","readOnly":true,"production":true,"agentAccess":"ask","group":"Team","sshEnabled":true,"sshHost":"bastion","sshPort":2222,"sshUser":"me","sshKeyFile":"/keys/id_ed25519"}"#,
        #"{"id":"\#(other)","name":"lower id","kind":"mysql"}"#,
        #"{"id":"\#(id)","name":"Old class","kind":"redis","productionClass":"production"}"#,
        #"{"id":"\#(id)","name":"Old class, not","kind":"redis","productionClass":"notProduction","production":true}"#,
        #"{"id":"\#(id)","name":"Old class, odd","kind":"redis","productionClass":"maybe","production":true}"#,
        #"{"id":"\#(id)","name":"A newer kind","kind":"cassandra"}"#,
        #"{"id":"\#(id)","name":"A newer TLS","kind":"postgres","sslMode":"verify-ca"}"#,
        #"{"id":"\#(id)","name":"A newer access","kind":"postgres","agentAccess":"write"}"#,
        #"{"id":"\#(id)","name":"A newer certificate","kind":"kafka","clientCertificate":"pkcs11"}"#,
        #"{"id":"\#(id)","name":"Port as text","kind":"postgres","port":"5432"}"#,
        #"{"id":"\#(id)","name":"Port whole","kind":"postgres","port":5432.0}"#,
        #"{"id":"\#(id)","name":"Nulls","kind":"postgres","host":null,"port":null,"sshPort":null,"agentAccess":null,"origin":null}"#,
        #"{"id":"not-a-uuid","name":"Bad id","kind":"postgres"}"#,
        #"{"name":"No id","kind":"postgres"}"#,
        #"{"id":"\#(id)","kind":"postgres"}"#,
        #"{"id":"\#(id)","name":"Host a number","kind":"postgres","host":5}"#,
        #"{"id":"\#(id)","name":"Origin","kind":"postgres","origin":{"kind":"compose","project":"shop","service":"db","folder":"/repo/shop","zeta":[1,2.5,"x",null,true],"Alpha":{"b":1,"a":2}}}"#,
        #"{"id":"\#(id)","name":"Odd origin","kind":"postgres","origin":"somewhere"}"#,
        #"{"id":"\#(id)","name":"S3","kind":"s3","provider":"minio","pathStyle":true,"awsProfile":"dev","location":"us-east-1","host":"localhost","port":9000}"#,
        #"{"id":"\#(id)","name":"Kafka","kind":"kafka","schemaRegistry":"http://registry:8081","registryUser":"u","clientCertificate":"pem","clientCertificateFile":"/certs/client.pem","tokenURL":"https://idp/token","oauthScope":"kafka","kerberosService":"kafka","authSource":"OAUTHBEARER"}"#,
        #"{"id":"\#(id)","name":"Escapes / \" \\ \t é 😀 \u0001","kind":"sqlite","filePath":"/data/a b/c.db"}"#,
        #"{"id":"\#(id)","name":"Extra fields","kind":"postgres","password":"made-up-pw","whatever":1}"#,
        #""a string""#,
        #"[1]"#,
    ]

    private func encoded(_ connection: DatabaseConnection) -> String {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        return (try? encoder.encode(connection)).map { String(decoding: $0, as: UTF8.self) } ?? "not written"
    }

    func testAnEntryReadAndWrittenAgain() {
        SharedAnswers.check(
            "database", "connection-entry",
            Self.entries.map { entry in
                let connection = try? JSONDecoder().decode(DatabaseConnection.self, from: Data(entry.utf8))
                return SharedAnswers.Case(["entry": entry], connection.map { encoded($0) as Any } ?? NSNull())
            })
    }

    /// Files: the store loads each, then saves its first connection again,
    /// which writes the file — entries it couldn't read kept as they were.
    func testTheFileWrittenAgain() throws {
        let files = [
            #"{"version":1,"connections":[\#(Self.entries[0]),\#(Self.entries[6]),\#(Self.entries[2])]}"#,
            #"{"version":1,"connections":[\#(Self.entries[1])]}"#,
            #"{"version":2,"connections":[\#(Self.entries[17]),{"odd":true},\#(Self.entries[21])],"newer":"kept?"}"#,
            #"{"version":1,"connections":[{"odd":true}]}"#,
            #"{"version":1,"connections":[]}"#,
            #"{"connections":"no"}"#,
            "not json",
        ]
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("answers-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        var cases: [SharedAnswers.Case] = []
        for (index, text) in files.enumerated() {
            let file = folder.appendingPathComponent("connections-\(index).json")
            try text.write(to: file, atomically: true, encoding: .utf8)
            let store = DatabaseStore(file: file, secrets: MemoryDatabaseSecrets())
            var answer: [String: Any] = [
                "names": store.connections.map(\.name), "unread": store.unreadCount, "note": store.fileNote.map { _ in "set aside" as Any } ?? NSNull(),
            ]
            if let first = store.connections.first {
                try store.save(first, password: "made-up-pw")
                let written = try String(contentsOf: file, encoding: .utf8)
                XCTAssertFalse(written.contains("made-up-pw"))
                answer["written"] = written
            } else {
                answer["written"] = NSNull()
            }
            cases.append(SharedAnswers.Case(["file": text], answer))
        }
        SharedAnswers.check("database", "connections-file", cases)
    }
}
