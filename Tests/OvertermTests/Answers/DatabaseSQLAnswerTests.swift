import XCTest

@testable import OvertermCore

/// SQL as text, for the Rust side (`SharedAnswers`, docs/rust-answers.md):
/// where a text's statements are, what one does, what an agent may run
/// unasked, its tokens and tables, and what the caret is writing.
final class DatabaseSQLAnswerTests: XCTestCase {
    /// `SQLTextTests`' and `AgentSQLTests`' statements, and the awkward ones.
    static let statements = [
        "select 1;  select 2 ;\n\nselect 3", "select ';' as a; select \"x;y\" from t", "select 1 -- no; split\n; select 2",
        "/* a; b */ select 1; # mysql; comment\nselect 2", "create function f() returns int as $$ select 1; $$ language sql; select 2",
        "select 'it''s; fine'; select 'a\\'b;c'", " ;; \n ", "select 1;\nselect 2;\n\nselect 3", "  -- note\n/* x */ select 1",
        "WITH x AS (select 1) select * from x", "insert into t values (1)", "DELETE FROM orders", "delete from orders where id = 1",
        "update users set name = 'where'", "drop table users", "truncate t", "select * from t", "DROP TABLE IF EXISTS public.users CASCADE",
        "select * from orders o join public.users as u on u.id = o.user_id left join items where x", "update `shop`.`orders` set x = 1",
        "SELECT * FROM users WHERE name = 'DELETE me'", "WITH t AS (SELECT 1) SELECT * FROM t", "-- a comment saying UPDATE\nSELECT 1",
        "WITH gone AS (DELETE FROM users RETURNING id) SELECT * FROM gone", "SELECT * INTO backup FROM users", "UPDATE users SET name = 'x'",
        "EXPLAIN ANALYZE DELETE FROM users", "EXPLAIN ANALYZE REFRESH MATERIALIZED VIEW totals", "WITH t AS (SELECT 1) SELECT * INTO backup FROM t",
        "WITH t AS (SELECT 1) REPLACE INTO kept SELECT * FROM t", "WITH t AS (SELECT 1) DELETE/**/FROM users", "SELECT 1; SET ROLE admin",
        "SELECT 1;", "-- counted\r\nSELECT count(*) FROM users", #"SELECT '\'; DELETE FROM users; --'"#,
        #"WITH t AS (SELECT '\') DELETE FROM users WHERE name = ''"#, "SELECT 1 /*! INTO OUTFILE '/tmp/x' */", "/*! DELETE FROM users */ SELECT 1",
        "SELECT 1 /*M! INTO @x */", "SELECT 1 /* /* */ ' */ ; DELETE FROM users --'", "DELETE FROM users --\nSELECT 1",
        "-- a\rDELETE FROM users --\nSELECT 1", "WITH t AS (SELECT 1) -- a\r'\nDELETE FROM users WHERE name = ''",
        "WITH t AS (SELECT $$'$$) DELETE FROM users WHERE name = ''", "WITH t AS (SELECT $a$'$a$) DELETE FROM users WHERE name = ''",
        "WITH t AS (SELECT 1 AS [']) DELETE FROM users WHERE name = ''", "WITH t AS (SELECT 1 AS `'`) DELETE FROM users WHERE name = ''",
        "WITH t AS (SELECT 1) # '\nDELETE FROM users WHERE name = ''", "WITH t AS (SELECT 5--'\n) DELETE FROM users WHERE name = ''",
        "SELECT '''a'b'''; DROP TABLE users; SELECT ''", "SELECT ‘'’; DROP TABLE users; SELECT ''", #"SELECT * FROM users WHERE path LIKE 'C:\\%'"#,
        "SELECT data #> '{a,b}' FROM t", "SELECT ARRAY['a','b'][1]", "SELECT $1::int", "SELECT `select`, `a b` FROM t", "SELECT a -- b's\nFROM t",
        "SELECT a --b\nFROM t", "SELECT 7 // 2", "SELECT 'it''s'", "SELECT ''", "SELECT \"it's\" FROM t /* that's all */",
        "SELECT " + String(repeating: "[", count: 300) + "1]", "SELECT [[1, 2], [3]], a[1]", "SELECT [[1], [']]", "PRAGMA table_info(users)",
        "PRAGMA main.index_list('users')", "PRAGMA user_version", "PRAGMA foreign_key_check;", "pragma journal_mode", "PRAGMA user_version = 5",
        "PRAGMA user_version(5)", "PRAGMA main.journal_mode=off", "PRAGMA writable_schema = 1", "PRAGMA optimize", "PRAGMA wal_checkpoint(TRUNCATE)",
        "PRAGMA/**/user_version/**/=/**/5", "PRAGMA \"main\".user_version = 5", "PRAGMA main.\"user_version\" = 5", "PRAGMA main.\"user_version\"(5)",
        "PRAGMA main.[user_version] = 5", "PRAGMA main.`user_version` = 5",
        // Placeholders (DB-G7).
        "select * from t where id = :id and name = :name", "select x::int, :a, a[1:n], @v := 1, $1, ? from t where s = ':no' -- :no\n and y = :y_2",
        "select :a:b, ::c, :1, :_x, ä:a, a:b", "select $tag$ :no $tag$, :yes", "select [x]:a, :é",
        // Awkward: empty, cut short, unicode, nothing but a comment.
        "", ";", "select 'unclosed", "select \"unclosed", "select `unclosed", "/* unclosed", "select $$ unclosed", "select $x", "select $ab-c$",
        "-- only a comment", "# only", "/* only */", "select 'ü'; select 'ç' ; -- é\nselect '😀'", "SELECT\u{00A0}1;\u{2003}SELECT 2\u{3000}",
        "select 1\r\n;\r\nselect 2", "DeLeTe FrOm t WhErE x", "update t set a = 1 -- where\n", "update t set a = 1 /* where */",
        "UPDATE t SET a = 'x' WHERE_NOT = 1", "DELETE FROM t WHERE\tid = 1", "select [a b] from [my table]", "select \"a\"\"b\" from `c``d`",
        "insert into s.t (a) values ('x;y')", "select * from a, b c, d as e", "SELECT * FROM t1 NATURAL JOIN t2 USING (id)",
        "select ㄱ from 테이블 별명", "select * from \"Schema\".\"Table\" \"T\"", "DROP", "DROP VIEW v", "TRUNCATE TABLE big",
        "VALUES (1), (2)", "TABLE users", "SHOW TABLES", "DESCRIBE users", "DESC users", "EXPLAIN SELECT 1", "COPY t TO '/tmp/x'",
        "WITH RECURSIVE r AS (SELECT 1 UNION ALL SELECT n FROM r) SELECT * FROM r", "select 1 as \"x\" -- ;\n",
        "SELECT * FROM t WHERE a = 'x\\' OR 1=1", "SELECT /* nested /* comment */ 1", "SELECT 'a' 'b'",
        "select 1 /", "select 1 -", "select a--b", "SELECT \u{2018}x\u{2019}", "SELECT 'x' -- \r\n",
    ]

    private func orNull(_ text: String?) -> Any { text.map { $0 as Any } ?? NSNull() }

    private func range(_ range: NSRange) -> [Int] { [range.location, range.length] }

    private func token(_ token: SQLText.Token) -> [String] {
        switch token {
        case .word(let word): ["word", word]
        case .quoted(let name): ["quoted", name]
        case .string: ["string"]
        case .symbol(let symbol): ["symbol", String(symbol)]
        }
    }

    func testWhatAStatementSaysAndDoes() {
        SharedAnswers.check(
            "database", "sql-text",
            Self.statements.map { text in
                let ns = text as NSString
                let answer: [String: Any] = [
                    "statements": SQLText.statements(in: text).map { ["range": range($0), "text": ns.substring(with: $0)] },
                    "placeholders": SQLText.placeholders(in: text).map { ["name": $0.name, "range": range($0.range)] as [String: Any] },
                    "replaced": SQLText.replacingPlaceholders(in: text) { $0.hasPrefix("n") ? nil : "<\($0)>" },
                    "verb": SQLText.verb(of: text),
                    "only-reads": SQLText.onlyReads(text),
                    "danger": SQLText.danger(of: text) ?? NSNull(),
                    "stripped": SQLText.stripped(text),
                    "agent-reads": SQLText.agentReads(text),
                    "agent-text": SQLText.agentText(text),
                    "reads-alike": SQLText.readsAlike(text),
                    "is-one": SQLText.isOne(text),
                    "tokens": SQLText.tokens(in: text).map(token),
                    "first-tokens": SQLText.tokens(in: text, limit: 3).map(token),
                    "tables": SQLText.tables(in: text).map { ["name": $0.name, "schema": orNull($0.schema), "alias": orNull($0.alias)] },
                ]
                return SharedAnswers.Case(["text": text], answer)
            })
    }

    func testTheStatementAtTheCaret() {
        let texts = ["select 1;\nselect 2;\n\nselect 3", "  select 1  ;  ", ";;", "", "a; b; c", "select 'é😀'; select 2"]
        var cases: [SharedAnswers.Case] = []
        for text in texts {
            for caret in 0...((text as NSString).length + 1) {
                let found = SQLText.statement(at: caret, in: text)
                cases.append(SharedAnswers.Case(["text": text, "caret": caret], found.map(range) ?? NSNull()))
            }
        }
        SharedAnswers.check("database", "statement-at", cases)
    }

    func testWhatTheCaretIsWriting() {
        let befores = [
            "select * from ord", "select * from public.us", "select * from orders o join ", "select o.to", "select \"Users\".", "select * from orders where sta",
            "sel", "", "select `s`.`t`.c", "insert into ", "update sch.", "describe x.", "select a, ", "select f(", "select é", "select tablé.cö",
            "SELECT * FROM t WHERE x = 1 AND ", "select * from\n\tpub", "delete from \"Odd Name\".", "select [x].", "select 1.", "from.",
        ]
        SharedAnswers.check(
            "database", "completion-context",
            befores.map { before in
                let answer: [String: Any] =
                    switch SQLText.completionContext(before: before) {
                    case .table(let schema, let prefix): ["table": ["schema": orNull(schema), "prefix": prefix]]
                    case .qualifiedColumn(let table, let prefix): ["qualified-column": ["table": table, "prefix": prefix]]
                    case .any(let prefix): ["any": ["prefix": prefix]]
                    }
                return SharedAnswers.Case(["before": before], answer)
            })
    }
}
