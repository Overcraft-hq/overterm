import XCTest

@testable import OvertermAPI
@testable import OvertermCore

/// Bruno's scripts, tests and assertions run (`APIScriptRuntime` over
/// `APIScriptPrelude`), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md). A test's milliseconds are left out, and an error
/// the JavaScript engine words itself is recorded as such: JavaScriptCore's
/// and Boa's words differ, what Overterm's prelude says doesn't.
final class APIScriptAnswerTests: XCTestCase {
    static func input() -> APIScriptInput {
        var input = APIScriptInput()
        input.requestName = "Get user"
        input.collectionName = "Shop"
        input.environmentName = "Local"
        input.variables = ["baseUrl": "http://localhost:3000", "token": "t0k", "id": "7"]
        input.runtime = ["count": "2", "user": #"{"id":7}"#]
        input.runtimeJSON = ["count": "2", "user": #"{"id":7}"#]
        input.environment = ["baseUrl": "http://localhost:3000", "token": "t0k"]
        input.requestVars = ["id": "7"]
        input.folderVars = ["scope": "folder"]
        input.collectionVars = ["who": "collection"]
        input.processEnv = ["HOME_URL": "http://p.test"]
        input.request = APIScriptRequest(
            url: "http://localhost:3000/users/7", method: "POST", headers: ["Content-Type": "application/json", "X-Old": "1"], body: #"{"name":"Ada"}"#,
            timeout: 5000)
        input.response = APIResponse(
            status: 201, headers: [.init(name: "Content-Type", value: "application/json"), .init(name: "X-Trace", value: "abc")],
            body: Data(#"{"id":7,"name":"Ada","tags":["a","b"],"nested":{"ok":true},"n":1.5}"#.utf8), duration: 42.4,
            url: URL(string: "http://localhost:3000/users/7"))
        return input
    }

    static let scripts: [(String, String)] = [
        ("pre", "bru.setVar('next', 3); bru.setVar('obj', {a: [1, 2]}); bru.setEnvVar('token', 'new'); bru.deleteVar('count');"),
        ("pre", "console.log('hi', 1, {a: 1}, [2], null, undefined); console.warn('w'); console.error('e'); console.info('i'); console.debug('d');"),
        (
            "pre",
            "bru.setVar('got', [bru.getVar('count'), bru.getVar('user').id, bru.getVar('token'), bru.getVar('missing'), bru.hasVar('id'), bru.hasVar('nope')]);"
        ),
        (
            "pre",
            "bru.setVar('names', [bru.getEnvName(), bru.getCollectionName(), bru.getEnvVar('token'), bru.getProcessEnv('HOME_URL'), bru.getRequestVar('id'), bru.getFolderVar('scope'), bru.getCollectionVar('who')].join('|'));"
        ),
        ("pre", "bru.setVar('text', bru.interpolate('{{baseUrl}}/users/{{id}}?t={{token}}&m={{missing}}'));"),
        (
            "pre",
            "req.setHeader('Authorization', 'Bearer ' + bru.getVar('token')); req.deleteHeader('x-old'); "
                + "req.setUrl(req.getUrl() + '?x=1'); req.setMethod('put'); req.setBody({b: 2}); req.setTimeout(1000);"
        ),
        (
            "pre",
            "bru.setVar('r', [req.getUrl(), req.getMethod(), req.getName(), req.getHeader('content-type'), Object.keys(req.getHeaders()).sort().join(','), JSON.stringify(req.getBody()), req.getTimeout()].join(' / '));"
        ),
        ("pre", "req.setBody(null);"), ("pre", "req.setBody('plain text');"), ("pre", "req.setHeaders({A: '1'});"),
        (
            "pre",
            "bru.setNextRequest('Login');"
        ), ("pre", "bru.setNextRequest(null);"), ("pre", "bru.runner.skipRequest();"),
        (
            "pre", "bru.runner.stopExecution();"
        ),
        ("pre", "bru.runner.setNextRequest('Other');"),
        ("pre", "throw new Error('boom');"), ("pre", "throw 'a string';"), ("pre", "require('lodash');"), ("pre", "bru.sendRequest({url: 'x'});"),
        (
            "pre",
            "bru.someNewThing(1);"
        ), ("pre", "bru.setVar('b64', [btoa('hello é'), atob('aGVsbG8=')]);"),
        (
            "pre",
            "return; "
                + "bru.setVar('never', 1);"
        ),
        ("pre", "bru.setVar('sleep', typeof bru.sleep(10).then);"), ("pre", "bru.setGlobalEnvVar('g', 1);"),
        (
            "post",
            "bru.setVar('res', [res.getStatus(), res.status, res.getStatusText ? res.getStatusText() : null, res.getHeader('x-trace'), res.getBody().name, res.body.tags.length, res.getResponseTime(), res.getUrl ? res.getUrl() : null]);"
        ),
        (
            "post",
            "res.setBody({replaced: true});"
        ),
        (
            "post", "bru.setVar('path', [res('name'), res('tags[1]'), res('nested.ok'), res('missing.deep')]);"
        ),
        (
            "tests",
            """
            test("status is 201", function () { expect(res.getStatus()).to.equal(201); });
            test("fails", function () { expect(res.getStatus()).to.equal(200); });
            test("deep", function () { expect(res.getBody().tags).to.eql(["a", "b"]); expect({a: {b: 1}}).to.deep.equal({a: {b: 1}}); });
            test("include", function () { expect("hello").to.include("ell"); expect([1, 2]).to.include(2); expect(res.getBody()).to.have.property("name", "Ada"); });
            test("types", function () { expect(1).to.be.a("number"); expect("x").to.be.a("string"); expect([]).to.be.an("array"); expect(null).to.be.null; expect(undefined).to.be.undefined; expect(true).to.be.true; expect(0).to.be.false; });
            test("compare", function () { expect(5).to.be.above(3); expect(5).to.be.below(3); });
            test("length", function () { expect([1, 2, 3]).to.have.lengthOf(3); expect("ab").to.have.length(2); expect({}).to.be.empty; });
            test("not", function () { expect(1).to.not.equal(2); expect([1]).to.not.be.empty; expect(1).not.to.equal(1); });
            test("throws a thing", function () { throw new Error("own error"); });
            test("assert", function () { assert.equal(1, 1); assert.isTrue(false, "custom message"); });
            test("oneOf and match", function () { expect(2).to.be.oneOf([1, 2]); expect("abc").to.match(/b/); expect(1.5).to.be.closeTo(1.4, 0.2); expect(NaN).to.be.NaN; expect(1).to.exist; });
            test("keys", function () { expect({a: 1, b: 2}).to.have.all.keys("a", "b"); expect({a: 1}).to.have.keys(["b"]); });
            """
        ),
        ("tests", "test('async', async function () { expect(1).to.equal(1); });"),
        ("tests", "expect(1).to.equal(2);"),
    ]

    nonisolated(unsafe) static let assertions: [[[Any]]] = [
        [
            ["res.status", "eq 201"], ["res.status", "neq 200"], ["res.body.id", "gt 5"], ["res.body.id", "lte 7"], ["res.body.name", "contains Ad"],
            ["res.body.name", "matches ^A"], ["res.body.tags", "length 2"], ["res.body.name", "isString"], ["res.body.n", "isNumber"],
            ["res.body.nested.ok", "isBoolean"], ["res.body.tags", "isArray"], ["res.body.nested", "isJson"], ["res.body.missing", "isUndefined"],
            ["res.body.name", "startsWith A"], ["res.body.name", "endsWith x"], ["res.body.id", "between 1 9"], ["res.body.name", "in Ada, Bob"],
            ["res.body.name", "notIn Bob"], ["res.body.tags", "isNotEmpty"], ["res.body.name", "eq \"Ada\""], ["res.body.id", "eq '7'"],
            ["res.headers['x-trace']", "eq abc"], ["res.responseTime", "lt 10000"], ["res.body.nope.deep", "isDefined"], ["res.status", "weird 1"],
            ["res.body.name", "eq {{who}}"],
        ].map { [$0[0], $0[1], true] },
        [["res.status", "eq 500", false], ["res.status", "eq 201", true]],
    ]

    nonisolated(unsafe) static let captures: [[[Any]]] = [
        [["id", "res.body.id", true], ["name", "res('name')", true], ["all", "res.body.nested", true], ["off", "1", false], ["bad", "res.body.nope.deep", true], ["sum", "1 + 2", true]]
    ]

    static func outcome(_ outcome: APIScriptOutcome) -> [String: Any] {
        [
            "runtime": outcome.runtime, "runtimeJSON": outcome.runtimeJSON, "deleted": outcome.deleted, "environment": outcome.environment,
            "tests": outcome.tests.map { ["name": $0.name, "passed": $0.passed, "error": $0.error ?? NSNull(), "isAssertion": $0.isAssertion] as [String: Any] },
            "logs": outcome.logs.map { [$0.level.rawValue, $0.text] }, "nextRequest": outcome.nextRequest ?? NSNull(), "skip": outcome.skip, "stop": outcome.stop,
            "request": outcome.request.map {
                [
                    "url": $0.url, "method": $0.method, "headers": $0.headers, "body": $0.body ?? NSNull(), "timeout": $0.timeout ?? NSNull(),
                    "bodyCleared": $0.bodyCleared,
                ] as [String: Any]
            } ?? NSNull(),
            "responseBody": outcome.responseBody ?? NSNull(), "failure": outcome.failure ?? NSNull(),
        ]
    }

    func testScriptsRun() async {
        let runtime = APIScriptRuntime()
        var cases: [SharedAnswers.Case] = []
        for (kind, script) in Self.scripts {
            let phase: APIScriptRuntime.Phase =
                switch kind {
                case "pre": .preRequest(script)
                case "post": .postResponse(script)
                default: .tests(script)
                }
            let result = await runtime.run(phase, input: Self.input())
            cases.append(SharedAnswers.Case(["phase": kind, "script": script], Self.outcome(result)))
        }
        for lines in Self.assertions {
            let pairs = lines.map { BruPair(key: $0[0] as! String, value: $0[1] as! String, enabled: $0[2] as! Bool) }
            let result = await runtime.run(.assertions(pairs), input: Self.input())
            cases.append(SharedAnswers.Case(["phase": "assertions", "lines": lines], Self.outcome(result)))
        }
        for lines in Self.captures {
            let pairs = lines.map { BruPair(key: $0[0] as! String, value: $0[1] as! String, enabled: $0[2] as! Bool) }
            let result = await runtime.run(.capture(pairs), input: Self.input())
            cases.append(SharedAnswers.Case(["phase": "capture", "lines": lines], Self.outcome(result)))
        }
        SharedAnswers.check("api", "script", cases)
    }
}
