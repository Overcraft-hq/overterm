import XCTest

@testable import OvertermDatabase

/// Oracle's console, its addresses and its values, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseOracleAnswerTests: XCTestCase {
    private func orNull(_ text: String?) -> Any { text.map { $0 as Any } ?? NSNull() }

    static let statements = [
        "SELECT * FROM emp;", "select 1 from dual", "SELECT * FROM t FOR UPDATE", "SELECT a INTO b FROM t", "WITH FUNCTION f RETURN 1 IS BEGIN RETURN 1; END; SELECT f FROM dual",
        "WITH x AS (SELECT 1 FROM dual) SELECT * FROM x", "DESC emp", "describe scott.\"Odd Name\";", "DESC a.b.c", "DESC", "EXEC dbms_stats.gather_table_stats('S', 'T');",
        "execute p", "BEGIN\n  UPDATE t SET a = 1;\n  DELETE FROM u;\nEND;", "DECLARE x NUMBER; BEGIN x := 1; END;", "<<lbl>> BEGIN NULL; END;",
        "CREATE OR REPLACE EDITIONABLE PROCEDURE p AS BEGIN DROP TABLE x; END;", "CREATE TABLE t (a NUMBER)", "CREATE OR REPLACE PACKAGE pk IS END;",
        "DROP TABLE emp PURGE", "TRUNCATE TABLE t", "DELETE FROM t", "DELETE FROM t WHERE id = 1", "UPDATE t SET a = 'WHERE'",
        "BEGIN EXECUTE IMMEDIATE 'DROP TABLE x'; END;", "BEGIN FOR r IN (SELECT * FROM t FOR UPDATE) LOOP NULL; END LOOP; END;",
        "SELECT q'[it's ; fine]' FROM dual", "SELECT nq'{x}' FROM dual", "SELECT eq'x' FROM dual", "SELECT 'a''b' -- x ;\nFROM dual", "SELECT 1 FROM dual\r-- x",
        "SELECT #x FROM t", "MERGE INTO t USING s ON (1=1)", "", "   ", "SELECT /* ; */ 1 FROM dual", "COMMIT", "SELECT 1 FROM dual; SELECT 2 FROM dual",
    ]

    func testTheConsole() {
        SharedAnswers.check(
            "database", "console-oracle",
            Self.statements.map { statement in
                let answer: [String: Any] = [
                    "statements": OracleText.statements(in: statement).map { [$0.location, $0.length] }, "words": OracleText.words(statement, count: 4),
                    "block": OracleText.isBlock(statement), "verb": OracleText.verb(of: statement), "only-reads": OracleText.onlyReads(statement),
                    "agent-reads": OracleText.agentReads(statement), "danger": orNull(OracleText.danger(of: statement)), "subject": orNull(OracleText.subject(of: statement)),
                    "stripped": OracleText.stripped(statement), "prepared": OracleText.prepared(statement),
                    "described": OracleText.described(statement).map { [orNull($0.owner), $0.name] as Any } ?? NSNull(),
                ]
                return SharedAnswers.Case(["statement": statement], answer)
            })
        let scripts = [
            "SELECT 1 FROM dual;\nBEGIN\n  NULL;\nEND;\n/\nSELECT 2 FROM dual;", "CREATE PROCEDURE p AS\nBEGIN\n  a;\n  b;\nEND;\n  /  \nDROP TABLE x;", "/\n/", "a;\r\n/\r\nb",
        ]
        SharedAnswers.check(
            "database", "oracle-statements", scripts.map { SharedAnswers.Case(["text": $0], OracleText.statements(in: $0).map { [$0.location, $0.length] }) })
        let names = ["EMP", "emp", "Odd Name", "A$B#C_1", "1X", "a\"b", "", "a.\"B c\"", " x . y "]
        SharedAnswers.check(
            "database", "oracle-names",
            names.map { name in
                SharedAnswers.Case(
                    ["name": name],
                    ["quoted": OracleText.quoted(name), "split": OracleText.splitName(name), "browse": OracleText.browse(CatalogTable(schema: "SCOTT", name: name), limit: 9)])
            })
        let types: [(String, Int?, Int?, Int?, Int?, String?)] = [
            ("VARCHAR2", 100, nil, nil, 25, "C"), ("VARCHAR2", 100, nil, nil, 100, "B"), ("NVARCHAR2", 200, nil, nil, 100, "C"), ("CHAR", nil, nil, nil, nil, nil),
            ("RAW", 16, nil, nil, nil, nil), ("NUMBER", 22, nil, nil, nil, nil), ("NUMBER", 22, nil, 0, nil, nil), ("NUMBER", 22, 10, 2, nil, nil),
            ("NUMBER", 22, 10, 0, nil, nil), ("NUMBER", 22, 5, nil, nil, nil), ("FLOAT", 22, 126, nil, nil, nil), ("FLOAT", nil, nil, nil, nil, nil), ("DATE", 7, nil, nil, nil, nil),
        ]
        func n(_ value: Int?) -> Any { value.map { $0 as Any } ?? NSNull() }
        SharedAnswers.check(
            "database", "oracle-types",
            types.map { t in
                SharedAnswers.Case(
                    ["type": t.0, "length": n(t.1), "precision": n(t.2), "scale": n(t.3), "char-length": n(t.4), "char-used": orNull(t.5)],
                    OracleText.typeName(t.0, length: t.1, precision: t.2, scale: t.3, charLength: t.4, charUsed: t.5))
            })
    }

    func testAddressesAndValues() {
        let addresses = [
            "db.example.com:1521/FREEPDB1", "//db/ORCL", "tcps://db:2484/svc?wallet=x", "host:1521:XE", "scott/tiger@db:1521/svc", "scott@db/svc", "u/p@ss@db/svc",
            "jdbc:oracle:thin:@db:1521/svc", "JDBC:ORACLE:THIN:@//db/svc", "[::1]:1521/svc", "(DESCRIPTION=(ADDRESS=...))", "", "db/svc:dedicated/inst", "bad host/svc",
            "db:x/svc", "db", "db::/svc",
        ]
        SharedAnswers.check(
            "database", "oracle-addresses",
            addresses.map { text in
                let filled = OracleAddress.parse(text)
                return SharedAnswers.Case(
                    ["text": text],
                    filled.map {
                        [
                            "host": $0.host, "port": $0.port.map { $0 as Any } ?? NSNull(), "service": $0.service, "sid": $0.sid, "tls": $0.tls,
                            "user": orNull($0.user), "password": orNull($0.password),
                        ] as Any
                    } ?? NSNull())
            })
        let numbers: [[UInt8]] = [
            [0x80], [0x00], [0xFF], [0xFF, 101], [0xC1, 2], [0xC1, 11], [0xC2, 2, 24], [0xC0, 51], [0xBF, 2], [0x3E, 100, 102], [0x3E, 99, 102], [0xC1, 2, 51],
            [0xC3, 2, 1, 1], [0xC1, 200], [], [0x3D, 101 - 12, 102], [0xC5, 13, 35, 57, 79], [0xBE, 6],
        ]
        SharedAnswers.check(
            "database", "oracle-numbers", numbers.map { SharedAnswers.Case(["bytes": $0.map(Int.init)], orNull(OracleValueText.number($0))) })
        let dates: [([UInt8], Bool)] = [
            ([120, 124, 1, 2, 4, 5, 6], false), ([120, 124, 12, 31, 1, 1, 1], false), ([120, 124, 1, 2, 4, 5, 6, 0, 0, 0, 0], false),
            ([120, 124, 1, 2, 4, 5, 6, 30, 0, 0, 0], false), ([120, 124, 1, 1, 1, 31, 1, 0, 0, 0, 0, 15, 30], true),
            ([120, 124, 1, 1, 23, 1, 1, 0, 0, 0, 0, 25, 60], true), ([120, 124, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0x81, 0x10], true), ([100, 99, 1, 1, 1, 1, 1], false),
            ([1, 2, 3], false), ([120, 124, 2, 29, 1, 1, 1, 0, 0, 0, 0, 20, 60], true),
        ]
        SharedAnswers.check(
            "database", "oracle-dates",
            dates.map { SharedAnswers.Case(["bytes": $0.0.map(Int.init), "zone": $0.1], orNull(OracleValueText.dateTime($0.0, withZone: $0.1))) })
        let intervals: [([UInt8], Bool)] = [
            ([0x80, 0, 0, 1, 66], true), ([0x7F, 0xFF, 0xFF, 0xFF, 54], true), ([0x80, 0, 0, 2, 63, 64, 65, 0x9D, 0xC4, 0x65, 0x00], false),
            ([0x80, 0, 0, 0, 59, 60, 60, 0x80, 0, 0, 0], false), ([1], false), ([1, 2], true),
        ]
        SharedAnswers.check(
            "database", "oracle-intervals",
            intervals.map { SharedAnswers.Case(["bytes": $0.0.map(Int.init), "year": $0.1], orNull(OracleValueText.interval($0.0, yearToMonth: $0.1))) })
        SharedAnswers.check("database", "oracle-hex", [[], [0, 255, 16]].map { SharedAnswers.Case(["bytes": $0], OracleValueText.hex($0.map(UInt8.init))) })
    }
}
