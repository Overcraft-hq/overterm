import XCTest

@testable import OvertermAPI
@testable import OvertermCore

/// A cURL command and a `.http` file made into requests (`CurlParser`,
/// `HTTPFileImporter`), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md).
final class APIImportAnswerTests: XCTestCase {
    static let commands: [String] = [
        "curl 'https://api.example.com/v1/users?page=2' \\\n  -H 'accept: application/json' \\\n  -H \"Authorization: Bearer t0k\" \\\n  --data-raw '{\"name\":\"Ada\",\"tags\":[\"a\"]}' \\\n  --compressed",
        "curl -XPUT https://x.test/a -d 'a=1&b=two%20words' -u ada:secret",
        "curl https://x.test/up -F file=@./cat.png -F 'title=A cat'",
        "curl -G https://x.test/s --data-urlencode q=ok --url-query x",
        "wget https://x.test",
        "curl -H 'a: b'",
        "curl http://example.test --data-urlencode 'name=a+b&c' -d 'x=1'",
        "/usr/bin/curl -I https://x.test/",
        "curl --request=DELETE --url=https://x.test/items/7",
        "curl -X BOGUS https://x.test/a",
        "curl https://x.test -d '[1, 2.5, 0.1, 1.0, 1e3, -7, true, null, \"é/\\u00e9\", {}, []]'",
        "curl https://x.test/j -H 'Content-Type: application/json' -d '{\"b\":1,\"B\":2,\"a\":{\"z\":[],\"y\":{}},\"A\":\"x\\\" : y\",\"10\":0,\"9\":0}'",
        "curl https://x.test/j -H 'Content-Type: application/json' -d 'not json'",
        "curl https://x.test/x -H 'Content-Type: text/xml' -d '<a>1</a>'",
        "curl https://x.test/t -d 'plain words'",
        "curl https://x.test/f -H 'Content-Type: application/x-www-form-urlencoded' -d 'a=%ZZ+b&c=d+e&&f'",
        "curl https://x.test/u -A 'Agent/1' -e https://ref.test -b 'k=v' -o out.txt -m 5 -s",
        "curl -HX-Key:v https://x.test/h",
        "curl https://x.test/q?x=1 -G -d a=1 -d b=2",
        "curl -u ada https://x.test/basic",
        "curl -u :pw https://x.test/basic",
        "curl -u 'a::b' https://x.test/basic",
        "curl -u '' https://x.test/basic",
        "curl $'https://x.test/a\\tb' -d $'line\\nnext'",
        "curl \"https://x.test/\\$HOME\" -H \"X: \\\"q\\\"\"",
        "curl https://x.test/a\\ b",
        "curl https://{{host}}/v1",
        "curl {{baseUrl}}/users/:id",
        "curl 'https://x.test/a%20b/c%2Fd'",
        "curl https://x.test/m -F 'bad' -F k=v",
        "curl https://x.test/e --data-urlencode 'just text'",
        "curl",
        "curl -X",
        "curl https://x.test/crlf\r\n-H 'a: b'",
        "curl https://user:pw@x.test:8443/p/ -X patch -d '{\"a\": \"\\u0001\\n\\t/\"}'",
        "curl 'https://x.test/?a=1&b=%26&c=%3D#frag' -H 'X-A:  spaced  '",
        "curl https://x.test -d '12345678901234567890'",
        "curl https://x.test/s -d '[01]'",
        "curl https://x.test/s -d '[99999999999999999999999, -9223372036854775809, 18446744073709551615, 1.0e0]'",
        "curl https://x.test/s -d '[\"\\b\\f\\r\\u001f\\u007f\\u2028\\\\\\\"\", 1e17, 1e16, 123456789012345678, -0.5, 0.0001, 0.00001, 1.5e300, 5e-324]'",
        "curl https://x.test/s -d '[1e2, {\"a\":1,\"a\":2}, -0, 0.30000000000000004]'",
        "curl https://x.test/k -d '{\"a1\":0,\"a01\":0,\"a10\":0,\"a2\":0,\"_x\":0,\"Z\":0,\"é\":0,\"e\":0,\"aa\":0,\"a b\":0,\"-\":0,\"ab\":0,\"AB\":0,\"Ab\":0,\"aB\":0,\"\":0,\"1\":0,\"01\":0,\"x9y\":0,\"x10y\":0,\"[\":0,\"~\":0,\"f\":0}'",
        "curl https://x.test -d '{\"n\": 12345678901234567890, \"f\": 3.14159265358979, \"e\": 2E-7}'",
    ]

    static let words: [String] = [
        #"curl 'a b' "c \"d\"" $'e\nf' g\ h"#, "a\\\nb c", "a\\\r\nb", "'unclosed", "\"unclosed \\\"", "x\\", "$'\\x41\\r'", "a\tb\nc\rd",
        "\"\\n\\$\\`\"", "''", "$", "a$'b'c", "a\r\nb", "é 'ü'",
    ]

    static let httpFiles: [String] = [
        "@host = http://localhost:3000\n@token = abc\n\n### List\n# @name List\nGET {{host}}/items?page=1\nAuthorization: Bearer {{token}}\n\n###\n\nPOST {{host}}/items HTTP/1.1\nContent-Type: application/json\nContent-Length: 20\n\n{\n  \"name\": \"x\"\n}\n\n> {% client.global.set(\"id\", response.body.id); %}\n",
        "GET http://x/items\r\n    ?page=1\r\n    &size=10\r\nContent-Type: application/json\r\n\r\n{\"a\": 1}\r\n",
        "GET http://x/a\n",
        "http://x/no-method\n",
        "// @name Login\nPOST https://x.test/login\nContent-Type: application/x-www-form-urlencoded\n\nuser=ada&pass=a%20b\n",
        "PUT https://x.test/x\nContent-Type: text/xml\n\n<a/>\n",
        "DELETE https://x.test/users/:id/posts/:post\n# a comment\nX-A: 1\n\nraw text\n> handler.js\n",
        "### only a separator\n###\n\n",
        "@empty =\nPATCH {{host}}\n&a=1\n\n[1, 2]\n",
        "GET https://x.test/a b c\nNoColon\n\n",
        "# @name  \nGET https://x.test/n\n",
        "OPTIONS http://x/\n###\nHEAD http://x/h HTTP/2\n",
        "",
    ]

    static func curl(_ command: String) -> Any {
        do {
            return ["text": try CurlParser.parse(command).text]
        } catch {
            return ["error": error.localizedDescription]
        }
    }

    static func imported(_ value: APIImport) -> [String: Any] {
        [
            "name": value.name, "root": value.root.name, "folders": value.root.folders.count,
            "requests": value.root.requests.map(\.file.text), "collection": value.collectionFile?.text ?? NSNull(),
            "environments": value.environments.map { [$0.name, $0.file.text] }, "notes": value.notes,
        ]
    }

    func testCurlCommandsMadeIntoRequests() {
        SharedAnswers.check("api", "curl", Self.commands.map { SharedAnswers.Case(["command": $0], Self.curl($0)) })
    }

    func testTheWordsACurlCommandIsSplitInto() {
        SharedAnswers.check("api", "curl-words", Self.words.map { SharedAnswers.Case(["command": $0], CurlParser.tokenize($0)) })
    }

    func testHTTPFilesMadeIntoRequests() {
        SharedAnswers.check(
            "api", "http-file", Self.httpFiles.map { SharedAnswers.Case(["text": $0], Self.imported(HTTPFileImporter.make($0, name: "requests"))) })
    }

    func testTheSmallPiecesImportersShare() {
        var cases: [SharedAnswers.Case] = []
        for text in ["a=1&b=x%20y", "a+b=c+d", "&&x", "k=", "k", "=v", "a=%ZZ", "a=%E9", "a=1=2", "é=ü"] {
            cases.append(SharedAnswers.Case(["formPairs": text], CurlParser.formPairs(text).map { [$0.key, $0.value] }))
        }
        for url in ["{{host}}/items?x=1", "https://h/items", "https://h", "http://h/a#f", "/plain", "", "{{host}}", "{{a}x", "a?b"] {
            cases.append(SharedAnswers.Case(["displayPath": url], HTTPFileImporter.displayPath(url)))
        }
        for url in ["http://x/a?b=1&c=%26&d=%3D%23#f", "x?&&a", "x", "x?a=b=c", "x?=v&k"] {
            cases.append(SharedAnswers.Case(["queryPairs": url], APIRequestModel.queryPairs(of: url).map { [$0.key, $0.value] }))
        }
        for url in ["{{h}}/users/:id/posts/:post", "http://localhost:3000/:a/:a", "/:x-y_z/:", "http://h/:b%20c?q=:d", ":first/:second"] {
            cases.append(SharedAnswers.Case(["pathParams": url], APIRequestModel.pathParamNames(in: url)))
        }
        SharedAnswers.check("api", "import-pieces", cases)
    }

    static let postman: [String] = [
        #"{"info": {"name": "Shop", "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json", "description": "The shop's API"}, "auth": {"type": "bearer", "bearer": [{"key": "token", "value": "{{token}}"}]}, "variable": [{"key": "baseUrl", "value": "http://localhost:3000"}, {"key": "n", "value": 3}, {"key": "f", "value": 0.5}, {"key": "b", "value": true}, {"key": "off", "value": "x", "disabled": true}, {"value": "no key"}], "item": [{"name": "Users", "description": {"content": "People"}, "item": [{"name": "Get user", "request": {"method": "GET", "header": [{"key": "Accept", "value": "application/json"}, {"key": "X-Off", "value": "1", "disabled": true}], "url": {"raw": "{{baseUrl}}/users/:id?full=1", "query": [{"key": "full", "value": "1"}, {"key": "off", "value": null, "disabled": true}], "variable": [{"key": "id", "value": "42"}]}}, "event": [{"listen": "test", "script": {"exec": ["pm.test(\"ok\", function () {", "  pm.response.to.have.status(200);", "  pm.environment.set(\"name\", pm.response.json().name);", "});"]}}]}]}, {"name": "Login", "request": {"method": "POST", "url": "{{baseUrl}}/login", "body": {"mode": "urlencoded", "urlencoded": [{"key": "user", "value": "ada"}]}, "auth": {"type": "noauth"}}}]}"#,
        #"{"info": {"name": "X", "schema": "getpostman"}, "auth": {"type": "bearer", "bearer": [{"key": "token", "value": "t"}]}, "item": [{"name": "Public", "auth": {"type": "noauth"}, "item": [{"name": "Open", "request": {"method": "GET", "url": "http://x"}}]}]}"#,
        #"{"info": {"name": "Scripted", "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"}, "event": [{"listen": "prerequest", "script": {"exec": ["pm.variables.set(\"a\", 1);"]}}, {"listen": "test", "script": {"exec": "pm.test(\"shared\", function () {});"}}, {"listen": "other", "script": {"exec": ["x"]}}, {"listen": "test", "script": {"exec": ["  "]}}], "item": [{"name": "One", "request": {"method": "GET", "url": "http://x/1"}}]}"#,
        #"{"info": {"name": "", "_postman_id": "1"}, "item": [{"name": "Bodies", "item": [{"name": "Raw JSON", "request": {"method": "PUT", "url": "http://x/a", "body": {"mode": "raw", "raw": "{\"a\": 1}", "options": {"raw": {"language": "json"}}}}}, {"name": "Raw XML", "request": {"method": "POST", "url": "http://x/a", "body": {"mode": "raw", "raw": "<a/>", "options": {"raw": {"language": "xml"}}}}}, {"name": "Raw guessed", "request": {"method": "POST", "url": "http://x/a", "body": {"mode": "raw", "raw": "  [1]"}}}, {"name": "Raw text", "request": {"method": "POST", "url": "http://x/a", "body": {"mode": "raw", "raw": "hello", "options": {"raw": {"language": "javascript"}}}}}, {"name": "Form", "request": {"method": "POST", "url": "http://x/a", "body": {"mode": "formdata", "formdata": [{"key": "file", "type": "file", "src": "./a.png"}, {"key": "many", "type": "file", "src": ["./b.png", "./c.png"]}, {"key": "t", "value": "v", "disabled": true}, {"value": "no key"}]}}}, {"name": "GraphQL", "request": {"method": "POST", "url": "http://x/graphql", "body": {"mode": "graphql", "graphql": {"query": "{ me { id } }", "variables": "{\"a\": 1}"}}}}, {"name": "GraphQL bare", "request": {"method": "POST", "url": "http://x/graphql", "body": {"mode": "graphql", "graphql": {"query": "{ a }", "variables": ""}}}}, {"name": "File", "request": {"method": "POST", "url": "http://x/up", "body": {"mode": "file", "file": {"src": "/tmp/x.bin"}}}}, {"name": "File none", "request": {"method": "POST", "url": "http://x/up", "body": {"mode": "file", "file": {}}}}, {"name": "Unknown mode", "request": {"method": "POST", "url": "http://x/up", "body": {"mode": "binary"}}}]}]}"#,
        #"{"info": {"name": "Auths"}, "item": [{"name": "Basic", "request": {"method": "get", "url": "http://x", "auth": {"type": "basic", "basic": [{"key": "username", "value": "ada"}, {"key": "password", "value": "pw"}]}}}, {"name": "Key in query", "request": {"method": "GET", "url": "http://x", "auth": {"type": "apikey", "apikey": [{"key": "key", "value": "k"}, {"key": "value", "value": "v"}, {"key": "in", "value": "query"}]}}}, {"name": "Key in header", "request": {"method": "GET", "url": "http://x", "auth": {"type": "apikey", "apikey": [{"key": "key", "value": "k"}]}}}, {"name": "OAuth", "request": {"method": "GET", "url": "http://x", "auth": {"type": "oauth2"}}}, {"name": "Odd", "request": {"method": "GET", "url": "http://x", "auth": {"type": 7}}}, {"name": "No type", "request": {"method": "GET", "url": "http://x", "auth": {}}}], "auth": {"type": "awsv4"}}"#,
        #"{"info": {"name": "Shapes"}, "item": [{"name": "String request", "request": "http://x/plain?a=1&b"}, {"name": "Bogus method", "request": {"method": "FETCH", "url": "http://x/b"}}, {"request": {"url": {"raw": "http://x/:a/:b"}}}, {"name": "Empty url", "request": {"url": {}}}, {"name": "No request"}, {"name": "Folder of odd", "item": [1, {"name": "x"}]}, {"name": "Described", "request": {"url": "http://x", "description": {"content": ""}}}, {"name": "Described too", "request": {"url": "http://x", "description": "Read this"}}, {"name": "Scripts", "request": {"url": "http://x"}, "event": [{"listen": "prerequest", "script": {"exec": ["pm.request.headers.add({key: 'X-Test', value: 'yes'});", "pm.request.headers.upsert(h);", "postman.setNextRequest('n');", "pm.sendRequest('x');"]}}]}], "variable": [{"key": "arr", "value": [1, 2]}]}"#,
        #"{"info": {"schema": "v1"}}"#,
        #"{"item": []}"#,
        #"{"info": {}, "item": []}"#,
    ]

    static let scripts: [String] = [
        "pm.request.headers.add({key: 'X-Test', value: 'yes'});", "pm.request.headers.add(header);",
        "pm.request.headers.upsert({ key : a , value : b.c });", "pm.response.to.have.status( 201 );", "pm.response.to.be.ok;",
        "pm.response.to.be.okay;", "pm.collectionVariables.get('x'); pm.globals.set('y', 1); pm.response.text(); pm.response.code;",
        "pm.response.responseTime > 200 && pm.response.headers.get('X')", "pm.expect(1).to.eql(1); postman.getEnvironmentVariable('a');",
        "pm.request.headers.add($x)",
    ]

    static func folder(_ folder: APIImport.Folder) -> [String: Any] {
        [
            "name": folder.name, "settings": folder.settings?.text ?? NSNull(), "requests": folder.requests.map(\.file.text),
            "folders": folder.folders.map { Self.folder($0) },
        ]
    }

    func testPostmanCollectionsMadeIntoRequests() {
        SharedAnswers.check(
            "api", "postman",
            Self.postman.map { text in
                guard let document = APIImport.parseDocument(Data(text.utf8)) else { return SharedAnswers.Case(["text": text], "unreadable") }
                guard let imported = try? PostmanImporter.make(document) else { return SharedAnswers.Case(["text": text], "refused") }
                return SharedAnswers.Case(
                    ["text": text],
                    [
                        "isPostman": PostmanImporter.isPostman(document), "name": imported.name, "root": Self.folder(imported.root),
                        "collection": imported.collectionFile?.text ?? NSNull(), "environments": imported.environments.count,
                        "notes": imported.notes,
                    ])
            })
        SharedAnswers.check("api", "postman-scripts", Self.scripts.map { SharedAnswers.Case(["script": $0], PostmanImporter.translate($0)) })
    }
}
