import XCTest

@testable import OvertermDatabase

/// Elasticsearch and OpenSearch as the client reads them, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseSearchAnswerTests: XCTestCase {
    private func orNull(_ text: String?) -> Any { text.map { $0 as Any } ?? NSNull() }

    private func result(_ r: QueryResult) -> [String: Any] {
        [
            "columns": r.columns, "types": r.types, "rows": r.rows.map { $0.map(orNull) }, "truncated": r.truncated, "message": orNull(r.message),
            "affected": r.affected.map { $0 as Any } ?? NSNull(),
        ]
    }

    func testRequests() {
        let requests = [
            "GET /orders/_search\n{\"query\": {\"match_all\": {}}}", "get orders/_count", "GET", "POST /orders/_search", "POST /_sql?format=json\n{\"query\": \"SELECT 1\"}",
            "POST /_plugins/_sql\n{}", "POST /orders/_doc\n{}", "PUT /orders", "DELETE /orders", "DELETE /logs-*", "DELETE /_all", "DELETE /orders/_doc/1",
            "DELETE /_data_stream/logs", "POST /orders/_delete_by_query\n{}", "POST /orders/_update_by_query", "GET /_security/user", "GET /_plugins/_security/api/x",
            "HEAD /orders", "PATCH /x", "FETCH /x", "# a comment\nGET /a\n// another\n", "GET https://host:9200/a%20b/_search?q=x#frag",
            "POST /_bulk\n{\"index\": {}}\n{\"a\": 1}\n{\n  \"b\": \"c/d\"\n}", "POST /_bulk\n{\"open\": ", "POST /orders/_msearch/template\n{}\n{\"q\": 1}",
            "POST /x/_search\n{\"script\": \"\"\"\nline \"one\"\n/two\n\"\"\"}", "POST /x\n\"\"\"unclosed", "GET /a,b/_search", "GET /%2Fodd/_doc", "   ", "",
            "GET   /spaced  ", "POST /_opendistro/_ppl\n{}",
        ]
        SharedAnswers.check(
            "database", "search-requests",
            requests.map { text in
                let answer: Any
                do {
                    let r = try SearchRequest.parse(text)
                    answer = [
                        "method": r.method, "path": r.path, "body": orNull(r.body), "route": r.route, "parts": r.parts, "endpoint": orNull(r.endpoint),
                        "indices": r.indices, "ndjson": r.isNDJSON, "reads": r.onlyReads, "agent": r.agentReads, "danger": orNull(r.danger), "verb": r.verb,
                    ]
                } catch {
                    answer = ["error": error.localizedDescription]
                }
                return SharedAnswers.Case(["text": text], ["request": answer, "subject": orNull(SearchText.subject(of: text))])
            })
        let consoles = [
            "GET /a\n{\n  \"q\": {\n\n  }\n}\n\nPOST /b\n{\"s\": \"x\n\"}\n# note\nGET /c", "", "noise\nGET /a", "get /lower\nGET /a",
            "POST /x\n\"\"\"\n\nblank inside\n\"\"\"\n\nGET /y", "GET /a\r\n\r\nGET /b",
        ]
        SharedAnswers.check(
            "database", "search-statements", consoles.map { SharedAnswers.Case(["text": $0], SearchText.statements(in: $0).map { [$0.location, $0.length] }) })
    }

    func testAnswers() {
        let get = try! SearchRequest.parse("GET /orders/_search")
        let head = try! SearchRequest.parse("HEAD /orders")
        let answers: [(String, SearchRequest, Int, Int)] = [
            (
                #"{"took": 3, "hits": {"total": {"value": 2, "relation": "eq"}, "hits": [{"_index": "o", "_id": "1", "_score": 1.5, "_source": {"b": 2, "a": "x"}}, {"_index": "o", "_id": "2", "_score": null, "_seq_no": 4, "_source": {"a": null, "c": [1]}}]}}"#,
                get, 200, 1
            ),
            (
                #"{"took": 3, "hits": {"total": {"value": 2, "relation": "eq"}, "hits": [{"_index": "o", "_id": "1", "_score": 1.5, "_source": {"b": 2, "a": "x"}}, {"_index": "o", "_id": "2", "_score": null, "_seq_no": 4, "_source": {"a": null, "c": [1]}}]}}"#,
                get, 200, 10
            ),
            (#"{"hits": {"total": {"value": 10000, "relation": "gte"}, "hits": [{"_index": "o", "_id": "1", "fields": {"f": [7], "g": [1, 2]}}]}, "aggregations": {"x": {}}}"#, get, 200, 10),
            (
                #"{"hits": {"total": 5, "hits": []}, "aggregations": {"by": {"buckets": [{"key": "a", "doc_count": 3, "avg": {"value": 1.5}}, {"key": 2, "key_as_string": "two", "doc_count": 2, "avg": {"value": null, "value_as_string": "n/a"}}]}}}"#,
                get, 200, 1
            ),
            (#"{"hits": {"total": 1, "hits": []}, "aggregations": {"total": {"value": 42}}}"#, get, 200, 10),
            (#"{"hits": {"total": 1, "hits": []}, "aggregations": {"a": {"value": 1}, "b": {"value": 2}}}"#, get, 200, 10),
            (#"{"columns": [{"name": "a", "type": "long"}, {"name": "b", "type": "text"}], "rows": [[1, "x"], [2, null]], "cursor": "c"}"#, get, 200, 10),
            (#"{"schema": [{"name": "n"}], "datarows": [[1], [2], [3]]}"#, get, 200, 2), (#"{"count": 12, "_shards": {}}"#, get, 200, 10),
            (#"[{"index": "b", "health": "green"}, {"health": "red", "index": "a", "extra": 1}]"#, get, 200, 10), ("[]", get, 200, 10),
            (#"{"acknowledged": true}"#, get, 200, 10), (#"{"result": "created", "_id": "abc"}"#, get, 201, 10), (#"{"result": "noop"}"#, get, 200, 10),
            (#"{"errors": true, "items": [{}, {}]}"#, get, 200, 10), (#"{"took": 1, "total": 3, "deleted": 3}"#, get, 200, 10), (#"{"total": 1, "updated": 1}"#, get, 200, 10),
            (#"{"z": {"b": [1, "/x"]}, "a": true}"#, get, 200, 10), ("health status index\ngreen open a\n\n", get, 200, 1), ("", get, 204, 10), ("42", get, 200, 10),
            ("", head, 404, 10), ("", head, 200, 10),
        ]
        var cases: [SharedAnswers.Case] = []
        for (index, (text, request, status, limit)) in answers.enumerated() {
            let answer = result(SearchResults.result(Data(text.utf8), request: request, status: status, limit: limit))
            cases.append(SharedAnswers.Case(["case": index, "data": text, "method": request.method, "status": status, "limit": limit], answer))
        }
        SharedAnswers.check("database", "search-results", cases)
        let errors: [(String, Int)] = [
            (#"{"error": {"type": "index_not_found_exception", "reason": "no such index [x]", "root_cause": [{"reason": "other"}]}}"#, 404),
            (
                #"{"error": {"type": "search_phase_execution_exception", "reason": "all shards failed", "caused_by": {"reason": "bad query"}, "failed_shards": [{"reason": {"reason": "shard said"}}]}}"#,
                400
            ),
            (#"{"error": {"root_cause": [{"reason": "same"}], "reason": "same"}}"#, 400), (#"{"error": "plain"}"#, 401), (#"{"message": "m"}"#, 403), (#"{"found": false}"#, 404),
            (#"{"x": 1}"#, 500), ("  plain text  ", 502), ("", 503), (#"{"error": {}}"#, 400),
        ]
        SharedAnswers.check(
            "database", "search-errors", errors.map { SharedAnswers.Case(["data": $0.0, "status": $0.1], SearchResults.error(Data($0.0.utf8), status: $0.1)) })
        let keys = [#"[{"b": 1, "a": {"x": 1}, "c": "q\"uote"}, {"z": 1}]"#, "{}", #"{"top": [{"k": 1}]}"#]
        SharedAnswers.check("database", "search-keys", keys.map { SharedAnswers.Case(["data": $0], SearchResults.orderedKeys(Data($0.utf8))) })
    }

    func testCatalogAddressesAuth() {
        let mappings = [
            #"{"orders": {"mappings": {"properties": {"name": {"type": "text", "fields": {"keyword": {"type": "keyword"}}}, "address": {"properties": {"city": {"type": "keyword"}}}, "geo": {"type": "nested", "properties": {"lat": {"type": "float"}}}, "bad": 1}}}, "old": {"mappings": {"_doc": {"properties": {"a": {"type": "long"}}}}}, "none": {}}"#,
            "x",
        ]
        SharedAnswers.check(
            "database", "search-mappings",
            mappings.map { text in
                let found = SearchCatalog.mappings(Data(text.utf8))
                return SharedAnswers.Case(["data": text], found.mapValues { $0.map { [$0.0, $0.1] } })
            })
        let counts = ["0", "1", "9999", "10000", "1500000", "2500000000", "x", "-3"]
        SharedAnswers.check(
            "database", "search-docs",
            counts.map { SharedAnswers.Case(["count": $0], ["docs": orNull(SearchCatalog.docs($0)), "hidden": SearchCatalog.isHidden($0)]) })
        let addresses = [
            "https://elastic:pa%40ss@host.example.com:9243/prefix", "host:9200", "http://h/", "localhost", "https://u@h", "my-deploy:dXMtZWFzdC0xLmF3cy5mb3VuZC5pbyRhYmMkZGVm",
            "x:dXMtZWFzdC0xLmF3cy5mb3VuZC5pbzo5MjQzJGFiYyRkZWY=", "x:bm90aGluZw", "", "https://", "http://[::1]:9200",
        ]
        SharedAnswers.check(
            "database", "search-addresses",
            addresses.map { text in
                let address = SearchAddress(text)
                return SharedAnswers.Case(
                    ["text": text],
                    address.map {
                        ["host": $0.host, "port": $0.port, "tls": $0.tls, "path": $0.path, "user": $0.user, "password": orNull($0.password)] as Any
                    } ?? NSNull())
            })
        let auths: [(String, String?)] = [("u", "p"), ("u", nil), ("", nil), ("", " "), ("", "Bearer tok"), ("", "apikey abc"), ("", "id:key"), ("", "encoded=="), ("é", "ü")]
        SharedAnswers.check(
            "database", "search-auth",
            auths.map { SharedAnswers.Case(["user": $0.0, "secret": orNull($0.1)], orNull(SearchAuth.header(user: $0.0, secret: $0.1))) })
        let hosts = ["search-x-abc.eu-west-1.es.amazonaws.com", "abc.us-east-1.aoss.amazonaws.com", "es.amazonaws.com", "localhost", "x.es.example.com"]
        SharedAnswers.check(
            "database", "search-aws",
            hosts.map { SharedAnswers.Case(["host": $0], ["service": SearchAWS.service(host: $0), "region": orNull(SearchAWS.region(host: $0))]) })
    }
}
