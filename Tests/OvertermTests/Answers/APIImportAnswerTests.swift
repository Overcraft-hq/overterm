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
}
