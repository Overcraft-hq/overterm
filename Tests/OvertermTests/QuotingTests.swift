import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

/// Quoting goes by scalar, never by Character: a combining mark after a
/// quote makes the two one Character, equal to no `'`, so an escape that
/// looked for one left it as it was — the quote then ended the word, and
/// the rest of a file's name or a cell was read as the command's own.
final class QuotingTests: XCTestCase {
    private static let mark = "\u{301}"
    private static let hostile = ["a'\(mark); id; '", "a\"\(mark); id; \"", "a`\(mark); id; `", "a\\\(mark)' \\\"\(mark)", "\\'\(mark)", "it's \"x\" `y` \\"]

    /// zsh gives back every word, as each of its quoters writes it.
    func testAShellReadsEachWordBack() throws {
        let quoters: [(String, (String) -> String)] = [
            ("ShellWord", ShellWord.quoted), ("ShellPaths", ShellPaths.shellQuoted), ("KubectlLine", KubectlLine.quoted),
            ("DockerCommands", DockerCommands.quote), ("AgentContainerSpec", AgentContainerSpec.quote), ("KubeProxyProblem", KubeProxyProblem.shellQuoted),
            ("ActivityPortHolder", ActivityPortHolder.quoted), ("AgentLaunch", AgentLaunch.quoted), ("BrowserNetworkText", BrowserNetworkText.quoted),
            ("Migrations", MigrationTool.word), ("ANSI-C", ShellWord.ansiC),
        ]
        let words = Self.hostile + ["='\(Self.mark)"]
        let all = quoters.flatMap { quoter in words.map { (name: quoter.0, word: $0, line: quoter.1($0)) } }
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/zsh")
        process.arguments = ["-f", "-c", "print -rN -- " + all.map(\.line).joined(separator: " ")]
        process.environment = ["LANG": "en_US.UTF-8", "LC_ALL": "en_US.UTF-8", "PATH": "/usr/bin:/bin"]
        let out = Pipe()
        process.standardOutput = out
        try process.run()
        let read = String(decoding: out.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self).components(separatedBy: "\0")
        process.waitUntilExit()
        XCTAssertEqual(read.count, all.count + 1)
        for (one, read) in zip(all, read) { XCTAssertTrue(Self.same(read, one.word), "\(one.name) wrote \(one.line)") }
    }

    /// What a statement's name or value is, read as its engine reads it.
    func testNoNameOrValueEndsTheStatementItIsIn() {
        let doubled: [(String, Unicode.Scalar, (String) -> String)] = [
            ("PostgreSQL name", "\"", SQLDialect.postgres.identifier), ("PostgreSQL value", "'", SQLDialect.postgres.literal),
            ("MySQL name", "`", SQLDialect.mysql.identifier), ("SQLite value", "'", SQLDialect.sqlite.literal),
            ("catalog value", "'", DatabaseDrivers.literal), ("catalog name", "\"", TableStructure.pgIdentifier),
            ("MySQL catalog name", "`", TableStructure.mysqlIdentifier), ("Oracle name", "\"", OracleText.quoted), ("ksqlDB name", "`", KsqlText.identifier),
            ("DynamoDB value", "'", DynamoEdits.literalString), ("Cypher name", "`", CypherText.name), ("a file's name", "\"", ResultExport.plainName),
        ]
        for (what, quote, write) in doubled {
            for word in Self.hostile { XCTAssertTrue(Self.same(Self.read(write(word), quote, backslash: false), word), "\(what): \(write(word))") }
        }
        let escaped: [(String, Unicode.Scalar, (String) -> String)] = [
            ("ClickHouse name", "`", SQLDialect.clickhouse.identifier), ("BigQuery value", "'", SQLDialect.bigquery.literal),
            ("MySQL value", "'", SQLDialect.mysql.literal), ("InfluxQL name", "\"", InfluxUserStatements.name), ("InfluxQL value", "'", InfluxUserStatements.literal),
            ("Cypher value", "'", Neo4jEdits.string), ("a Redis key", "\"", RedisProtocol.quoted), ("a RabbitMQ name", "\"", RabbitText.quoted),
            ("a connector's name", "\"", ConnectText.quoted), ("a topic's name", "\"", KafkaText.quoted), ("a Loki value", "\"", KubeLokiLogs.quoted),
        ]
        for (what, quote, write) in escaped {
            for word in Self.hostile {
                let written = write(word)
                // One that is bare has nothing in it that would need quotes.
                if !written.unicodeScalars.contains(quote) { continue }
                XCTAssertTrue(Self.same(Self.read(written, quote, backslash: true), word), "\(what): \(written)")
            }
        }
        XCTAssertEqual(SQLDialect.bigquery.literal("a\r\nb"), "'a\\r\\nb'", "a Windows line break is two scalars")
        XCTAssertEqual(ResultExport.text(.csv, columns: ["a"], rows: [["\"\(Self.mark),=1"]]), "a\n\"\"\"\(Self.mark),=1\"\n")
        XCTAssertEqual(ResultExport.text(.insert, columns: ["a"], rows: [["'\(Self.mark)); DROP"]], table: "t"), "INSERT INTO t (a) VALUES ('''\(Self.mark)); DROP');")
    }

    /// Every replacement of a quote or a backslash in the sources says
    /// `.literal`: without it Foundation goes by Character.
    func testEveryEscapeInTheSourcesIsLiteral() throws {
        let sources = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("Sources")
        let escape = try NSRegularExpression(pattern: ##"replacingOccurrences\(of: "(\\"|'|`|\\\\)", with: (#"[^"]*"#|"([^"\\]|\\.)*")\)"##)
        var files = 0
        for case let file as URL in try XCTUnwrap(FileManager.default.enumerator(at: sources, includingPropertiesForKeys: nil)) where file.pathExtension == "swift" {
            files += 1
            let text = try String(contentsOf: file, encoding: .utf8)
            for match in escape.matches(in: text, range: NSRange(text.startIndex..., in: text)) {
                XCTFail("\(file.lastPathComponent): \((text as NSString).substring(with: match.range)) — add `options: .literal`")
            }
        }
        XCTAssertGreaterThan(files, 500)
    }

    /// By scalar: `==` takes two spellings of one letter as the same.
    private static func same(_ read: String?, _ word: String) -> Bool { read.map { $0.unicodeScalars.elementsEqual(word.unicodeScalars) } ?? false }

    /// The word between quotes, nil when the quote closes before the end.
    private static func read(_ text: String, _ quote: Unicode.Scalar, backslash: Bool) -> String? {
        let scalars = Array(text.unicodeScalars)
        guard scalars.count >= 2, scalars.first == quote, scalars.last == quote else { return nil }
        var word = String.UnicodeScalarView()
        var at = 1
        while at < scalars.count - 1 {
            if scalars[at] == quote || backslash && scalars[at] == "\\" {
                guard at + 1 < scalars.count - 1, scalars[at] == "\\" || scalars[at + 1] == quote else { return nil }
                at += 1
            }
            word.append(scalars[at])
            at += 1
        }
        return String(word)
    }
}
