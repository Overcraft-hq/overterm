import XCTest

@testable import OvertermDatabase

/// InfluxDB's console and its answers, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md).
final class DatabaseInfluxAnswerTests: XCTestCase {
    private func orNull(_ text: String?) -> Any { text.map { $0 as Any } ?? NSNull() }

    static var statements: [String] {
        let from = "from(bucket: \"b\") |> range(start: -1h)"
        return [
            "SELECT mean(value) FROM cpu GROUP BY time(1m)", "SHOW TAG KEYS", "USE telegraf", "from(bucket: \"b\") |> range(start: -1h) |> filter(fn: (r) => r._field == \"to(\")",
            "from(bucket: \"b\") |> range(start: -1h) |> to(bucket: \"c\")", "import \"http\"\nhttp.post(url: \"https://x\", data: bytes(v: \"a\"))",
            "import \"sql\"\nsql.from(driverName: \"postgres\", dataSourceName: \"x\", query: \"SELECT 1\")", "SELECT * INTO copy FROM cpu", "WRITE cpu value=1",
            "DROP MEASUREMENT cpu", "CREATE DATABASE x", "from(bucket: \"b\")", "USE x\nDROP DATABASE x", "DELETE FROM cpu", "DELETE FROM cpu WHERE time < now() - 30d",
            "DROP SERIES", "DROP SERIES FROM cpu", "DELETE WHERE host = 'a'", "DELETE", "SELECT * FROM cpu",
            "import \"http\"\nx = \"${string(v: http.post(url: \"https://x\"))}\"", "import s \"slack\"\ns.message(text: \"a\")", "import \"http\"\nhttp[\"post\"](url: \"https://x\")",
            "import \"http\"\nsend = http.post\nsend(url: \"https://x\")", "import \"slack\"\n// import \"date\"\n\(from)", "import \"slack\"\nx = \"import \\\"date\\\"\"\n\(from)",
            "import \"slack\"\nx = \"import\"\ny = \"date\"\n\(from)", "import \"contrib/x/y\"\ny.z()", "SHOW DATABASES; SHOW USERS", "import \"strings\"\nimport \"date\"\n\(from)",
            "SELECT mean(v) FROM /^cpu/ WHERE h = 'it' AND x = 'y'", "SHOW DATABASES;", "\(from) |> yield(name: \"sent to(x)\")",
            "import \"date\"\n\(from) |> filter(fn: (r) => r.action == \"import\") // import", "SELECT /'/ INTO copy FROM cpu WHERE host !~ /'/",
            "USE shop\r\nSELECT 1", "WRITE a v=1\r\nb v=2", "WRITE my\\ load\\,all,host=a v=1", "USE \"my db\"", "use telegraf\nSELECT 1", "SELECT * FROM \"cpu load\" LIMIT 1",
            "SELECT * FROM telegraf.autogen.mem", "from(bucket: \"b\") |> filter(fn: (r) => r._measurement == \"disk\")", "WRITE weather,city=a temp=1",
            "WRITE a v=1\n# a comment\n b v=2 ", "WRITE", "WRITER x", "WRITE\tcpu v=1", "USE 'quoted';", "USE ``", "x = to", "wideTo(bucket: \"x\")", "a.to(x)",
            "f(to: 1)", "experimental.to(bucket: \"x\")", "influxdb [\"to\"]", "requests.do(method: \"GET\")", "mqtt.publish(x)", "import t \"experimental/http/requests\"",
            "import \"experimental/aggregate\"\n\(from)", "import j \"json\"\n\(from)", "SELECT * FROM \"db\".\"rp\".\"m\"", "SELECT * FROM a-b",
        ]
    }

    func testTheConsole() {
        SharedAnswers.check(
            "database", "console-influx",
            Self.statements.map { statement in
                let answer: [String: Any] = [
                    "verb": InfluxText.verb(of: statement), "flux": InfluxText.isFlux(statement), "only-reads": InfluxText.onlyReads(statement),
                    "agent-reads": InfluxText.agentReads(statement), "danger": orNull(InfluxText.danger(of: statement)),
                    "subject": orNull(InfluxText.subject(of: statement)), "line-protocol": orNull(InfluxText.lineProtocol(statement)),
                    "use": InfluxText.use(statement).map { [$0.database, $0.rest] as Any } ?? NSNull(),
                ]
                return SharedAnswers.Case(["statement": statement], answer)
            })
        let texts = [
            "SHOW DATABASES; SHOW USERS\n\nfrom(bucket: \"b\")\n  |> range(start: -1h)\n  |> filter(fn: (r) => r.host == \"a;b\") // a ; in a comment",
            "WRITE cpu,host=a value=1 1700000000000000000\ncpu,host=b value=2;3 1700000000000000000\n\nSELECT 1;SELECT 2", "", "\n \n", "USE x\r\nSELECT 'a;b' -- ;\r\n\r\nSHOW",
            "SELECT \"x;\" /* ; */; SELECT 'it\\'s;'", "a\u{2028}b",
        ]
        SharedAnswers.check(
            "database", "influx-statements",
            texts.map { SharedAnswers.Case(["text": $0], InfluxText.statements(in: $0).map { [$0.location, $0.length] }) })
        var v1 = DatabaseConnection(name: "i", kind: .influxdb)
        v1.location = "1"
        var v2 = v1
        v2.location = "2"
        SharedAnswers.check(
            "database", "influx-browse",
            [("shop", "cpu"), ("my \"db\"", "a\"b")].map { schema, name in
                let table = CatalogTable(schema: schema, name: name)
                return SharedAnswers.Case(
                    ["schema": schema, "name": name],
                    ["v1": InfluxText.browse(table, connection: v1, limit: 7), "v2": InfluxText.browse(table, connection: v2, limit: 7), "quote": InfluxText.quote(name)])
            })
        let headers = ["1.8.10", "v2.7.11", "2.7.11", " 3.0.1 ", "x", "", "OSS v1", "4.0"]
        SharedAnswers.check(
            "database", "influx-version",
            headers.map { SharedAnswers.Case(["header": $0], InfluxVersion.from(header: $0)?.rawValue ?? NSNull()) })
    }

    func testTheAnswers() {
        let queries = [
            #"{"results": [{"statement_id": 0, "series": [{"name": "cpu", "tags": {"host": "a"}, "columns": ["time", "value"], "values": [["2024-01-01T00:00:00Z", 1.5], ["2024-01-01T00:01:00Z", null]]}, {"name": "mem", "tags": {"region": "eu", "host": "b"}, "columns": ["time", "free"], "values": [["t", 2]]}]}, {"statement_id": 1}]}"#,
            #"{"results": [{"error": "database not found: x"}]}"#, #"{"error": "bad"}"#, "not json",
            #"{"results": [{"series": [{"name": "m", "columns": ["a", "a", "b"], "values": [[1, 2, true], [3]]}]}]}"#,
        ]
        var cases: [SharedAnswers.Case] = []
        for text in queries {
            for limit in [1, 10] {
                let answer: Any
                do {
                    let statements = try InfluxParse.influxQL(Data(text.utf8))
                    answer = statements.map { series -> [String: Any] in
                        let result = InfluxParse.rows(series, limit: limit)
                        return ["columns": result.columns, "rows": result.rows.map { $0.map(orNull) }, "truncated": result.truncated]
                    }
                } catch {
                    answer = ["error": error.localizedDescription]
                }
                cases.append(SharedAnswers.Case(["data": text, "limit": limit], answer))
            }
        }
        SharedAnswers.check("database", "influx-query", cases)
        let csvs = [
            "#datatype,string,long,dateTime:RFC3339,double,string\n#group,false,false,false,false,true\n#default,_result,,,,\n,result,table,_time,_value,_field\n,,0,2024-01-01T00:00:00Z,1.5,usage\n,,0,2024-01-01T00:01:00Z,,usage\n\n#datatype,string,long,string,string\n#group,false,false,true,true\n#default,_result,,,\n,result,table,host,note\n,,1,a,\n",
            ",error,reference\n,bucket not found,\n", ",result,table,x\n,,0,\"a,\"\"b\"\"\nc\"\n", "", "a,b\n1,\n\n2,3\n", "a,\"b\nc\"\r\nx,y",
        ]
        var flux: [SharedAnswers.Case] = []
        for text in csvs {
            for limit in [1, 10] {
                let answer: Any
                do {
                    let result = try InfluxParse.flux(text, limit: limit)
                    answer = ["columns": result.columns, "types": result.types, "rows": result.rows.map { $0.map(orNull) }, "truncated": result.truncated]
                } catch {
                    answer = ["error": error.localizedDescription]
                }
                let plain = InfluxParse.plainCSV(text, limit: limit)
                flux.append(
                    SharedAnswers.Case(
                        ["csv": text, "limit": limit],
                        [
                            "flux": answer, "csv": InfluxParse.csv(text),
                            "plain": ["columns": plain.columns, "rows": plain.rows.map { $0.map(orNull) }, "truncated": plain.truncated],
                            "column": InfluxParse.column("_value", of: plain),
                        ]))
            }
        }
        SharedAnswers.check("database", "influx-csv", flux)
    }
}
