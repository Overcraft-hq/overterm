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

/// The request view's own words before anything is sent: why Copy as cURL
/// or Prettify did nothing, the environment, the undefined variables, a
/// credential moved to the keychain, and a request's own settings.
@MainActor
final class APIRequestViewModelTests: XCTestCase {
    private var dir: URL!

    override func setUp() async throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("request-view-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: dir)
    }

    private func model(_ text: String) -> (APIRequestModel, () -> String) {
        let model = APIRequestModel(url: dir.appendingPathComponent("R.bru"), text: text, workspace: nil)
        var buffer = text
        model.onEdit = { buffer = $0 }
        return (model, { buffer })
    }

    // MARK: API-U9 — said, never a beep alone

    func testCopyAsCurlSaysWhyItCopiedNothing() {
        let (model, _) = model("get {\n  url: http://x/\n  auth: digest\n}\n\nauth:digest {\n  username: a\n  password: b\n}\n")
        model.copyCurl()
        XCTAssertEqual(model.curlProblem, APIRequestPlan.Problem.unsupportedAuth(BruFile.AuthMode.digest.title).errorDescription)
        // The request changed: what was said may no longer hold.
        model.update { $0.authMode = .none }
        XCTAssertNil(model.curlProblem)
    }

    func testPrettifySaysTheJSONError() {
        let (model, buffer) = model("post {\n  url: http://x/\n  body: json\n}\n\nbody:json {\n  {\"a\": 1,,}\n}\n")
        model.prettifyBody()
        let problem = model.prettifyProblem ?? ""
        XCTAssertTrue(problem.hasPrefix("Not JSON: "), problem)
        XCTAssertFalse(buffer().contains("\"a\": 1\n"), "the body is left as it was")
        model.update { $0.setBody(.json, "{\"a\":1}") }
        XCTAssertNil(model.prettifyProblem)
        model.prettifyBody()
        XCTAssertNil(model.prettifyProblem)
        XCTAssertEqual(model.file.body(.json), "{\n  \"a\": 1\n}")
    }

    func testAnEmptyBodyIsSaidSo() {
        XCTAssertThrowsError(try APIRequestModel.prettyJSON("  \n")) { error in
            XCTAssertEqual(error.localizedDescription, "Not JSON: the body is empty.")
        }
    }

    // MARK: API-U3 — the environment in the address bar and the summary

    /// A checkout with two collections, each with environments.
    private func twoCollections() throws -> (APIWorkspace, BrunoCollection, BrunoCollection) {
        for name in ["one", "two"] {
            let root = dir.appendingPathComponent(name, isDirectory: true)
            try FileManager.default.createDirectory(at: root.appendingPathComponent("environments"), withIntermediateDirectories: true)
            try "{\"version\":\"1\",\"name\":\"\(name)\"}".write(to: root.appendingPathComponent("bruno.json"), atomically: true, encoding: .utf8)
            for environment in ["Local", "Staging"] {
                try "vars {\n  baseUrl: http://\(environment.lowercased())\n}\n".write(
                    to: root.appendingPathComponent("environments/\(environment).bru"), atomically: true, encoding: .utf8)
            }
        }
        let workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.setRoot(dir)
        workspace.loadNow()
        let one = try XCTUnwrap(workspace.collections.first { $0.name == "one" })
        let two = try XCTUnwrap(workspace.collections.first { $0.name == "two" })
        workspace.selectedRoot = one.root
        return (workspace, one, two)
    }

    func testTheChipPicksForItsOwnCollectionNotThePanels() throws {
        let (workspace, one, two) = try twoCollections()
        let request = APIRequestModel(url: two.root.appendingPathComponent("R.bru"), text: "get {\n  url: {{baseUrl}}/\n}\n", workspace: workspace)
        XCTAssertEqual(request.collection?.root.standardizedFileURL, two.root.standardizedFileURL)
        workspace.pickEnvironment("Staging", for: two)
        XCTAssertEqual(request.environmentName, "Staging", "the request's collection's pick")
        XCTAssertNil(workspace.environmentName, "the panel's collection's pick is left alone")
        workspace.pickEnvironment("Local", for: one)
        XCTAssertEqual(workspace.environmentName, "Local", "the panel's own collection: the panel's pick")
        XCTAssertEqual(request.environmentName, "Staging")
        XCTAssertEqual(workspace.setup(for: request.url, file: request.file).environmentName, "Staging", "and Send uses it")
    }

    func testAResultKeepsTheEnvironmentItWasSentWith() async throws {
        var setup = APIExecution.Setup(file: BruFile(parsing: "get {\n  url: \n}\n"))
        setup.environmentName = "Staging"
        let result = await APIExecution.run(setup, client: APIClient(), scripts: APIScriptRuntime())
        XCTAssertNotNil(result.error, "nothing to send to")
        XCTAssertEqual(result.environmentName, "Staging")
    }

    // MARK: API-U4 — undefined variables, before Send

    private func settles(_ seconds: Double = 3, _ condition: () -> Bool) async -> Bool {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            if condition() { return true }
            try? await Task.sleep(nanoseconds: 50_000_000)
        }
        return condition()
    }

    func testTheUndefinedVariablesAreTheURLsAndHeadersNamesNothingDefines() {
        let (model, _) = model("get {\n  url: {{baseUrl}}/users/{{id}}?q={{$guid}}\n}\n\nheaders {\n  X-Key: {{key}}\n  ~X-Off: {{off}}\n}\n\nvars:pre-request {\n  id: 7\n}\n")
        model.refreshUndefined()
        XCTAssertEqual(model.undefinedVariables, ["baseUrl", "key"], "dynamic, request-defined and switched-off headers' aren't")
    }

    func testTheyAreSaidEvenWhenThePlanWouldBeRefused() throws {
        let file = BruFile(parsing: "get {\n  url: {{host}}/x\n  auth: digest\n}\n")
        XCTAssertThrowsError(try APIRequestPlan.make(file, context: .init()))
        XCTAssertEqual(APIRequestPlan.unresolved(file, context: .init()), ["host"])
    }

    func testTheyAreWorkedOutAgainAfterAPauseNotOnEveryDraw() async throws {
        let root = dir.appendingPathComponent("c", isDirectory: true)
        try FileManager.default.createDirectory(at: root.appendingPathComponent("environments"), withIntermediateDirectories: true)
        try "{\"version\":\"1\",\"name\":\"C\"}".write(to: root.appendingPathComponent("bruno.json"), atomically: true, encoding: .utf8)
        try "vars {\n  baseUrl: http://x\n}\n".write(to: root.appendingPathComponent("environments/Local.bru"), atomically: true, encoding: .utf8)
        let workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.setRoot(dir)
        workspace.loadNow()
        let request = APIRequestModel(url: root.appendingPathComponent("R.bru"), text: "get {\n  url: {{baseUrl}}/x\n}\n", workspace: workspace)
        let ok = await settles { request.undefinedVariables == ["baseUrl"] }
        XCTAssertTrue(ok, "no environment: \(request.undefinedVariables)")
        workspace.environmentName = "Local"
        let defined = await settles { request.undefinedVariables.isEmpty }
        XCTAssertTrue(defined, "Local defines it: \(request.undefinedVariables)")
        request.setURL("{{baseUrl}}/{{id}}")
        XCTAssertTrue(request.undefinedVariables.isEmpty, "not yet: after a pause in typing")
        let typed = await settles { request.undefinedVariables == ["id"] }
        XCTAssertTrue(typed, "\(request.undefinedVariables)")
    }

    // MARK: API-U8 — a credential typed into the file, moved to the keychain

    func testWhatLooksLikeACredential() {
        XCTAssertTrue(APIRequestModel.looksLikeCredential("sk_live_abcdefgh1234", field: "token"))
        XCTAssertTrue(APIRequestModel.looksLikeCredential("eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.abc", field: "apiKey"))
        XCTAssertFalse(APIRequestModel.looksLikeCredential("{{token}}", field: "token"), "already a variable")
        XCTAssertFalse(APIRequestModel.looksLikeCredential("", field: "token"))
        XCTAssertFalse(APIRequestModel.looksLikeCredential("abc", field: "token"), "too short to be one")
        XCTAssertFalse(APIRequestModel.looksLikeCredential("sk_live_abcdefgh1234", field: "username"), "not a secret's field")
        XCTAssertEqual(APIRequestModel.variableName("X-API-Key"), "X-API-Key")
        XCTAssertEqual(APIRequestModel.variableName("api key!"), "apikey")
        XCTAssertNil(APIRequestModel.variableName("  "))
    }

    private func oneCollection(_ environment: String) throws -> (APIWorkspace, MemorySecretStore, URL) {
        let root = dir.appendingPathComponent("c", isDirectory: true)
        try FileManager.default.createDirectory(at: root.appendingPathComponent("environments"), withIntermediateDirectories: true)
        try "{\"version\":\"1\",\"name\":\"C\"}".write(to: root.appendingPathComponent("bruno.json"), atomically: true, encoding: .utf8)
        try environment.write(to: root.appendingPathComponent("environments/Local.bru"), atomically: true, encoding: .utf8)
        let store = MemorySecretStore()
        let workspace = APIWorkspace(secrets: store, scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.setRoot(dir)
        workspace.loadNow()
        return (workspace, store, root)
    }

    func testMovingATokenToASecretIsOneEditAndTheKeychain() throws {
        let (workspace, store, root) = try oneCollection("vars {\n  baseUrl: http://x\n}\n")
        let text =
            "meta {\n  name: R\n  type: http\n  seq: 1\n}\n\nget {\n  url: {{baseUrl}}/\n  body: none\n  auth: bearer\n}\n\nauth:bearer {\n  token: sk_live_abcdefgh1234\n}\n"
        let request = APIRequestModel(url: root.appendingPathComponent("R.bru"), text: text, workspace: workspace)
        var edits: [String] = []
        request.onEdit = { edits.append($0) }
        XCTAssertNotNil(request.secretOffer(.bearer))
        XCTAssertNil(request.secretOffer(.bearer)?.environment, "no environment: said, nothing to move to")
        workspace.environmentName = "Local"
        let offer = try XCTUnwrap(request.secretOffer(.bearer))
        XCTAssertEqual(offer, APIRequestModel.SecretOffer(block: "auth:bearer", field: "token", name: "token", environment: "Local"))
        request.moveToSecret(offer)
        XCTAssertEqual(edits.count, 1, "one edit to the buffer")
        let written = try XCTUnwrap(edits.first)
        XCTAssertEqual(written, text.replacingOccurrences(of: "token: sk_live_abcdefgh1234", with: "token: {{token}}"), "only the value changed")
        XCTAssertEqual(BruFile(parsing: written).text, written, "and it round-trips")
        XCTAssertEqual(store.value(collection: root, environment: "Local", name: "token"), "sk_live_abcdefgh1234")
        let environment = try String(contentsOf: root.appendingPathComponent("environments/Local.bru"), encoding: .utf8)
        XCTAssertEqual(environment, "vars {\n  baseUrl: http://x\n}\n\nvars:secret [\n  token\n]\n")
        XCTAssertNil(request.secretOffer(.bearer), "a variable now: nothing to offer")
        XCTAssertEqual(try request.plan().header("Authorization"), "Bearer sk_live_abcdefgh1234", "and it is still sent")
    }

    func testAnAPIKeyTakesItsHeadersNameAndAClashTakesTheNext() throws {
        let (workspace, store, root) = try oneCollection("vars {\n  X-API-Key: someone-elses-value\n}\n")
        workspace.environmentName = "Local"
        let text = "get {\n  url: http://x/\n  auth: apikey\n}\n\nauth:apikey {\n  key: X-API-Key\n  value: abcdef1234567890\n  placement: header\n}\n"
        let request = APIRequestModel(url: root.appendingPathComponent("R.bru"), text: text, workspace: workspace)
        let offer = try XCTUnwrap(request.secretOffer(.apikey))
        XCTAssertEqual(offer.name, "X-API-Key")
        request.moveToSecret(offer)
        XCTAssertEqual(request.file.value("value", in: "auth:apikey"), "{{X-API-Key2}}")
        XCTAssertEqual(store.value(collection: root, environment: "Local", name: "X-API-Key2"), "abcdef1234567890")
        let collection = try XCTUnwrap(workspace.collection)
        XCTAssertEqual(workspace.environmentFile("Local", in: collection)?.variables.first?.value, "someone-elses-value")
    }

    func testASecretsNameIsOneNothingAboveTheEnvironmentHolds() throws {
        let (workspace, store, root) = try oneCollection("vars {\n  baseUrl: http://x\n}\n")
        workspace.environmentName = "Local"
        let collection = try XCTUnwrap(workspace.collection)
        // The request's own variable `token` would win over the
        // environment's: the secret takes the next name.
        let text =
            "get {\n  url: http://x/\n  auth: bearer\n}\n\nauth:bearer {\n  token: sk_live_abcdefgh1234\n}\n\nvars:pre-request {\n  token: other-value-B\n}\n"
        let request = APIRequestModel(url: root.appendingPathComponent("R.bru"), text: text, workspace: workspace)
        request.moveToSecret(try XCTUnwrap(request.secretOffer(.bearer)))
        XCTAssertEqual(request.file.value("token", in: "auth:bearer"), "{{token2}}")
        XCTAssertEqual(store.value(collection: root, environment: "Local", name: "token2"), "sk_live_abcdefgh1234")
        XCTAssertEqual(try request.plan().header("Authorization"), "Bearer sk_live_abcdefgh1234", "the value moved is the one sent")
        // What a script set on the environment this run, and a runtime
        // variable, win too.
        workspace.session.environmentOverrides[collection.root.path + "|Local"] = ["apiKey": "OLD"]
        XCTAssertEqual(try workspace.addSecret("apiKey", value: "NEW-value-123", environment: "Local", in: collection), "apiKey2")
        workspace.session.runtime[collection.root] = ["session": "OLD"]
        XCTAssertEqual(try workspace.addSecret("session", value: "NEW-value-123", environment: "Local", in: collection), "session2")
        XCTAssertEqual(
            try workspace.addSecret("plain", value: "v-123", environment: "Local", in: collection, shadowing: ["plain": "v-123"]), "plain",
            "the same value above is no clash")
    }

    func testAKeychainThatRefusesLeavesTheLiteralAndTheEnvironmentAsTheyWere() throws {
        let root = dir.appendingPathComponent("c", isDirectory: true)
        try FileManager.default.createDirectory(at: root.appendingPathComponent("environments"), withIntermediateDirectories: true)
        try "{\"version\":\"1\",\"name\":\"C\"}".write(to: root.appendingPathComponent("bruno.json"), atomically: true, encoding: .utf8)
        let environmentText = "vars {\n  baseUrl: http://x\n}\n"
        let environmentURL = root.appendingPathComponent("environments/Local.bru")
        try environmentText.write(to: environmentURL, atomically: true, encoding: .utf8)
        let workspace = APIWorkspace(secrets: RefusingSecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.setRoot(dir)
        workspace.loadNow()
        workspace.environmentName = "Local"
        let text = "get {\n  url: http://x/\n  auth: bearer\n}\n\nauth:bearer {\n  token: sk_live_abcdefgh1234\n}\n"
        let request = APIRequestModel(url: root.appendingPathComponent("R.bru"), text: text, workspace: workspace)
        var edits: [String] = []
        request.onEdit = { edits.append($0) }
        request.moveToSecret(try XCTUnwrap(request.secretOffer(.bearer)))
        XCTAssertEqual(edits, [], "the literal stays")
        XCTAssertEqual(request.file.value("token", in: "auth:bearer"), "sk_live_abcdefgh1234")
        XCTAssertEqual(try String(contentsOf: environmentURL, encoding: .utf8), environmentText, "no secret declared")
        XCTAssertEqual(request.secretNote, APIWorkspace.SecretError.notStored("token").localizedDescription, "and why is said")
    }

    // MARK: API-U7 — a request's own timeout and redirects, a host's certificate

    /// Bruno's own settings block, as its writer lays it out
    /// (bruno-lang's settings fixtures).
    func testBrunosSettingsKeysAreReadAndWrittenBackByteForByte() {
        let text = "get {\n  url: http://x/\n}\n\nsettings {\n  encodeUrl: true\n  followRedirects: false\n  maxRedirects: 0\n  timeout: 60000\n}\n"
        var file = BruFile(parsing: text)
        XCTAssertEqual(file.text, text, "read and written back, the same bytes")
        XCTAssertEqual(file.requestTimeout, 60000)
        XCTAssertEqual(file.followsRedirects, false)
        file.requestTimeout = 5000
        XCTAssertEqual(file.text, text.replacingOccurrences(of: "timeout: 60000", with: "timeout: 5000"), "only the value changed")
        XCTAssertEqual(BruFile(parsing: file.text).text, file.text)
        file.followsRedirects = nil
        file.requestTimeout = nil
        XCTAssertEqual(file.text, "get {\n  url: http://x/\n}\n\nsettings {\n  encodeUrl: true\n}\n", "back to the app's: the keys go")
        XCTAssertNil(file.followsRedirects, "maxRedirects: 0 went too: the app's, as picked")
    }

    /// `maxRedirects: 0` alone is Bruno's "don't": App's takes it out, and
    /// so does Follow; Don't keeps it.
    func testTheRedirectsPickerGoesBackToTheAppsFromMaxRedirectsZero() {
        let text = "get {\n  url: http://x/\n}\n\nsettings {\n  encodeUrl: true\n  maxRedirects: 0\n}\n"
        var file = BruFile(parsing: text)
        XCTAssertEqual(file.followsRedirects, false, "maxRedirects: 0 is Bruno's \"don't\" too")
        file.followsRedirects = false
        XCTAssertEqual(file.text, text.replacingOccurrences(of: "  maxRedirects: 0\n", with: "  maxRedirects: 0\n  followRedirects: false\n"))
        file.followsRedirects = nil
        XCTAssertNil(file.followsRedirects)
        XCTAssertEqual(file.text, "get {\n  url: http://x/\n}\n\nsettings {\n  encodeUrl: true\n}\n")
        file = BruFile(parsing: text)
        file.followsRedirects = true
        XCTAssertEqual(file.followsRedirects, true)
        XCTAssertEqual(file.text, "get {\n  url: http://x/\n}\n\nsettings {\n  encodeUrl: true\n  followRedirects: true\n}\n")
        XCTAssertNil(BruFile(parsing: "settings {\n  maxRedirects: 5\n}\n").followsRedirects, "another count isn't \"don't\"")
    }

    func testInheritAndZeroAreTheAppsTimeout() {
        XCTAssertNil(BruFile(parsing: "settings {\n  timeout: inherit\n}\n").requestTimeout)
        XCTAssertNil(BruFile(parsing: "settings {\n  timeout: 0\n}\n").requestTimeout)
        XCTAssertNil(BruFile(parsing: "get {\n  url: x\n}\n").followsRedirects)
        var file = BruFile(parsing: "get {\n  url: x\n}\n")
        file.requestTimeout = 1500
        file.followsRedirects = true
        XCTAssertEqual(file.text, "get {\n  url: x\n}\n\nsettings {\n  timeout: 1500\n  followRedirects: true\n}\n")
        file.requestTimeout = nil
        file.followsRedirects = nil
        XCTAssertEqual(file.text, "get {\n  url: x\n}\n", "the block goes with its last key")
    }

    func testARequestsOptionsAreItsOwnOverTheApps() throws {
        let tls = APITLSExceptions(file: dir.appendingPathComponent("support/API/RelaxedTLS.json"))
        let workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil, tls: tls)
        let root = dir.appendingPathComponent("c", isDirectory: true)
        let file = BruFile(parsing: "get {\n  url: https://dev.local/\n}\n\nsettings {\n  timeout: 2500\n  followRedirects: false\n}\n")
        var options = workspace.requestOptions(for: file, collection: root)
        XCTAssertEqual(options.timeout, 2.5)
        XCTAssertFalse(options.followRedirects)
        XCTAssertEqual(workspace.requestOptions(for: BruFile(parsing: "get {\n  url: x\n}\n"), collection: root), workspace.options, "none: the app's")
        try tls.set(true, host: "Dev.Local", in: root)
        options = workspace.requestOptions(for: file, collection: root)
        XCTAssertTrue(options.trusts("dev.local"))
        XCTAssertEqual(options.trusts("api.example.com"), !Settings.shared.apiVerifyTLS, "every other host as Settings says")
        XCTAssertFalse(workspace.requestOptions(for: file, collection: dir.appendingPathComponent("other")).unverifiedHosts.contains("dev.local"), "another collection's own")
        // Kept on this Mac, in Overterm's folder: read again by the next.
        XCTAssertTrue(APITLSExceptions(file: tls.file).isRelaxed("dev.local", in: root))
        try tls.set(false, host: "dev.local", in: root)
        XCTAssertFalse(APITLSExceptions(file: tls.file).isRelaxed("dev.local", in: root))
    }

    /// Two windows, two instances, one file: what one changes the other
    /// reads at once, a removal too, and neither writes back a stale map.
    func testAnExceptionChangedInOneWindowIsChangedInEvery() throws {
        let file = dir.appendingPathComponent("support/API/RelaxedTLS.json")
        let root = dir.appendingPathComponent("c", isDirectory: true)
        let one = APITLSExceptions(file: file)
        let other = APITLSExceptions(file: file)
        XCTAssertFalse(other.isRelaxed("dev.local", in: root), "read before anything was written")
        try one.set(true, host: "dev.local", in: root)
        XCTAssertTrue(other.isRelaxed("dev.local", in: root))
        try other.set(true, host: "api.local", in: root)
        try one.set(false, host: "dev.local", in: root)
        XCTAssertFalse(other.isRelaxed("dev.local", in: root), "taken off in one: off in the other")
        XCTAssertTrue(one.isRelaxed("api.local", in: root), "the other's exception kept, not overwritten")
        try other.set(true, host: "third.local", in: root)
        XCTAssertFalse(one.isRelaxed("dev.local", in: root), "the removal isn't written back by the other")
        XCTAssertEqual(one.relaxed(in: root), ["api.local", "third.local"])
    }

    /// A kept-alive connection was trusted when it was made: the client
    /// makes a new one when trust is taken back, and only then.
    func testTrustTakenBackIsTold() {
        var ledger = APIClient.TrustLedger()
        XCTAssertFalse(ledger.revokes(.init()), "nothing trusted before")
        XCTAssertFalse(ledger.revokes(.init(unverifiedHosts: ["dev.local"])), "one more trusted")
        XCTAssertFalse(ledger.revokes(.init(unverifiedHosts: ["dev.local", "api.local"])))
        XCTAssertTrue(ledger.revokes(.init(unverifiedHosts: ["api.local"])), "an exception taken off")
        XCTAssertFalse(ledger.revokes(.init(unverifiedHosts: ["api.local"])), "told once")
        XCTAssertFalse(ledger.revokes(.init(verifyTLS: false)), "Settings checks none: nothing taken back")
        XCTAssertTrue(ledger.revokes(.init(unverifiedHosts: ["api.local"])), "Settings checks again")
    }

    func testTheExceptionIsNeverInTheCollectionsFiles() {
        XCTAssertTrue(APITLSExceptions.defaultFile.path.hasPrefix(AppEnvironment.supportDirectory.path))
    }
}

/// A keychain that keeps nothing: SecItemAdd refusing.
@MainActor
private final class RefusingSecretStore: APISecretStore {
    func value(collection: URL, environment: String, name: String) -> String? { nil }
    func set(_ value: String?, collection: URL, environment: String, name: String) {}
}
