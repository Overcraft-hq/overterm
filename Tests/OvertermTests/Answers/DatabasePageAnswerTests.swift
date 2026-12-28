import XCTest

@testable import OvertermDatabase

/// What the Databases page decides without asking a database, for the Rust
/// side (`SharedAnswers`, docs/rust-answers.md): why the connection form
/// can't save yet (`DatabaseConnection.problem`), and the panel's groups
/// (`DatabaseConnectionGroups.sections`).
final class DatabasePageAnswerTests: XCTestCase {
    static let id = "0F8B1E3A-6C2D-4B5E-9A7F-1D2C3B4A5E6F"

    /// Each a `connections.json` entry, as the form would save it.
    static let entries: [String] = [
        #"{"id":"\#(id)","name":"","kind":"postgres","host":"db"}"#,
        #"{"id":"\#(id)","name":"  ","kind":"postgres","host":"db"}"#,
        #"{"id":"\#(id)","name":"Shop","kind":"postgres","host":""}"#,
        #"{"id":"\#(id)","name":"Shop","kind":"postgres","host":" "}"#,
        #"{"id":"\#(id)","name":"Shop","kind":"postgres","host":"db"}"#,
        #"{"id":"\#(id)","name":"Shop","kind":"postgres","host":"db","port":0}"#,
        #"{"id":"\#(id)","name":"Shop","kind":"postgres","host":"db","port":65535}"#,
        #"{"id":"\#(id)","name":"Shop","kind":"postgres","host":"db","port":65536}"#,
        #"{"id":"\#(id)","name":"Shop","kind":"postgres","host":"db","sshEnabled":true}"#,
        #"{"id":"\#(id)","name":"Shop","kind":"postgres","host":"db","sshEnabled":true,"sshHost":"bastion"}"#,
        #"{"id":"\#(id)","name":"Shop","kind":"clickhouse","host":"db","sshEnabled":true,"sshHost":"b"}"#,
        #"{"id":"\#(id)","name":"Local","kind":"sqlite"}"#,
        #"{"id":"\#(id)","name":"Local","kind":"sqlite","filePath":"~/a.db"}"#,
        #"{"id":"\#(id)","name":"Duck","kind":"duckdb"}"#,
        #"{"id":"\#(id)","name":"Duck","kind":"duckdb","filePath":":memory:"}"#,
        #"{"id":"\#(id)","name":"BQ","kind":"bigquery"}"#,
        #"{"id":"\#(id)","name":"BQ","kind":"bigquery","project":"p"}"#,
        #"{"id":"\#(id)","name":"GCS","kind":"gcs"}"#,
        #"{"id":"\#(id)","name":"S3","kind":"s3","host":""}"#,
        #"{"id":"\#(id)","name":"S3","kind":"s3","host":"s3.amazonaws.com"}"#,
        #"{"id":"\#(id)","name":"S3","kind":"s3","host":"s3.amazonaws.com","user":"AKIA"}"#,
        #"{"id":"\#(id)","name":"S3","kind":"s3","host":"s3.amazonaws.com","awsProfile":"dev"}"#,
        #"{"id":"\#(id)","name":"Ora","kind":"oracle","host":"db"}"#,
        #"{"id":"\#(id)","name":"Ora","kind":"oracle","host":"db","location":"sid"}"#,
        #"{"id":"\#(id)","name":"Ora","kind":"oracle","host":"db","database":"FREEPDB1"}"#,
        #"{"id":"\#(id)","name":"Cache","kind":"redis","host":"r","database":"x"}"#,
        #"{"id":"\#(id)","name":"Cache","kind":"redis","host":"r","database":"-1"}"#,
        #"{"id":"\#(id)","name":"Cache","kind":"redis","host":"r","database":"3"}"#,
        #"{"id":"\#(id)","name":"K","kind":"kafka","host":"a:9092,b:9092","sshEnabled":true,"sshHost":"b"}"#,
        #"{"id":"\#(id)","name":"K","kind":"kafka","host":"a","clientCertificate":"pem","sslMode":"disable"}"#,
        #"{"id":"\#(id)","name":"K","kind":"kafka","host":"a","clientCertificate":"pem","sslMode":"require"}"#,
        #"{"id":"\#(id)","name":"K","kind":"kafka","host":"a","clientCertificate":"pkcs12","sslMode":"require"}"#,
        #"{"id":"\#(id)","name":"K","kind":"kafka","host":"a","authSource":" oauthbearer "}"#,
        #"{"id":"\#(id)","name":"K","kind":"kafka","host":"a","authSource":"GSSAPI","kerberosService":"kafka/h@R"}"#,
        #"{"id":"\#(id)","name":"K","kind":"kafka","host":"a","authSource":"GSSAPI","kerberosService":"ka fka"}"#,
        #"{"id":"\#(id)","name":"K","kind":"kafka","host":"a","authSource":"GSSAPI","kerberosService":" kafka "}"#,
        #"{"id":"\#(id)","name":"M","kind":"mongodb","host":"a,b","sshEnabled":true,"sshHost":"b"}"#,
        #"{"id":"\#(id)","name":"M","kind":"mongodb","host":"a","srv":true,"sshEnabled":true,"sshHost":"b"}"#,
        #"{"id":"\#(id)","name":"M","kind":"documentdb","host":"a","sshEnabled":true,"sshHost":"b"}"#,
        #"{"id":"\#(id)","name":"P","kind":"prometheus","host":""}"#,
    ]

    func testProblems() throws {
        var cases: [SharedAnswers.Case] = []
        for entry in Self.entries {
            let connection = try JSONDecoder().decode(DatabaseConnection.self, from: Data(entry.utf8))
            cases.append(SharedAnswers.Case(["entry": entry], connection.problem ?? NSNull()))
        }
        SharedAnswers.check("database", "page-problem", cases)
    }

    /// Lists of connections: a name, its group, and whether it is production.
    static let lists: [[(String, String, Bool)]] = [
        [],
        [("a", "", false)],
        [("a", "Work", false), ("b", "", false), ("c", "", true), ("d", " Work ", false)],
        [("a", "", true), ("b", "Production", false), ("c", "Team", true)],
        [("a", "x", false), ("b", "y", false), ("c", "x", false)],
        [("a", "\t", true), ("b", "\t", false)],
    ]

    func testGroups() {
        var cases: [SharedAnswers.Case] = []
        for list in Self.lists {
            let connections = list.map { name, group, production in
                var connection = DatabaseConnection(name: name, kind: .postgres)
                connection.group = group
                connection.isProduction = production
                return connection
            }
            let input = list.map { ["name": $0.0, "group": $0.1, "production": $0.2] as [String: Any] }
            let sections = DatabaseConnectionGroups.sections(connections).map { section -> [String: Any] in
                ["title": section.title ?? NSNull(), "names": section.connections.map(\.name)]
            }
            cases.append(SharedAnswers.Case(["list": input], sections))
        }
        SharedAnswers.check("database", "page-groups", cases)
    }
}
