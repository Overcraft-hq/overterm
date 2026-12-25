import AppKit
import Foundation
import XCTest

@testable import Overterm

/// Saved passwords (browser daily driver, R3/R12): which site a login is
/// offered on, the exports' CSVs, who may save and fill, the lock, the
/// store — memory in tests, the keychain only under a test service.
@MainActor
final class BrowserLoginsTests: XCTestCase {
    private func origin(_ text: String) -> BrowserLoginOrigin { BrowserLoginOrigin(url: URL(string: text))! }

    // MARK: Sites

    func testAnOriginIsHttpOrHttpsWithItsSchemesOwnPortLeftOut() {
        XCTAssertEqual(origin("https://Example.COM:443/login").key, "https://example.com")
        XCTAssertEqual(origin("http://localhost:3000/").shown, "localhost:3000")
        XCTAssertEqual(origin("http://example.com:80").port, nil)
        XCTAssertNil(BrowserLoginOrigin(url: URL(string: "file:///tmp/login.html")))
        XCTAssertNil(BrowserLoginOrigin(url: URL(string: "about:blank")))
        XCTAssertNil(BrowserLoginOrigin(url: URL(string: "data:text/html,hi")))
        XCTAssertEqual(BrowserLoginOrigin(key: "https://example.com:8443"), origin("https://example.com:8443/"))
    }

    func testRegistrableDomainsByThePublicSuffixList() {
        XCTAssertEqual(BrowserLoginSite.registrableDomain("www.example.com"), "example.com")
        XCTAssertEqual(BrowserLoginSite.registrableDomain("a.b.example.com"), "example.com")
        XCTAssertEqual(BrowserLoginSite.registrableDomain("login.example.co.uk"), "example.co.uk")
        XCTAssertEqual(BrowserLoginSite.registrableDomain("shop.example.com.tr"), "example.com.tr")
        XCTAssertEqual(BrowserLoginSite.registrableDomain("me.github.io"), "me.github.io")
        XCTAssertEqual(BrowserLoginSite.registrableDomain("a.me.github.io"), "me.github.io")
        XCTAssertEqual(BrowserLoginSite.registrableDomain("app.vercel.app"), "app.vercel.app")
        for exactOnly in ["co.uk", "github.io", "localhost", "app.localhost", "printer.local", "127.0.0.1", "::1", "intranet", "web.test"] {
            XCTAssertNil(BrowserLoginSite.registrableDomain(exactOnly), exactOnly)
        }
    }

    /// The bundled Public Suffix List keeps a hosting service's tenants apart.
    func testHostingTenantsAreNeverOneSite() {
        XCTAssertFalse(BrowserPublicSuffixes.bundled.isEmpty, "Resources/public-suffix is bundled")
        let pairs = [
            ("alice-abc.a.run.app", "bob-def.a.run.app"), ("alice.s3.us-east-1.amazonaws.com", "bob.s3.us-east-1.amazonaws.com"),
            ("ec2-1-2-3-4.compute-1.amazonaws.com", "ec2-5-6-7-8.compute-1.amazonaws.com"), ("alice.us-east-1.elasticbeanstalk.com", "bob.us-east-1.elasticbeanstalk.com"),
            ("alice.1.azurestaticapps.net", "bob.1.azurestaticapps.net"), ("alice-8080.app.github.dev", "bob-8080.app.github.dev"),
            ("alice.gitpod.io", "bob.gitpod.io"), ("alice.devtunnels.ms", "bob.devtunnels.ms"), ("alice.vercel.app", "bob.vercel.app"),
        ]
        for (a, b) in pairs {
            XCTAssertNil(BrowserLoginSite.match(login: origin("https://\(a)"), page: origin("https://\(b)")), "\(a) / \(b)")
        }
        XCTAssertEqual(BrowserLoginSite.match(login: origin("https://example.co.uk"), page: origin("https://login.example.co.uk")), .sameSite)
    }

    func testThePublicSuffixRulesWildcardsAndExceptions() {
        let list = BrowserPublicSuffixes(text: "// comment\ncom\nuk\nco.uk\n*.ck\n!www.ck\n*.compute.example.com\n")
        XCTAssertEqual(list.registrableDomain("a.b.example.com"), "example.com")
        XCTAssertEqual(list.registrableDomain("x.example.co.uk"), "example.co.uk")
        XCTAssertNil(list.registrableDomain("co.uk"))
        XCTAssertNil(list.registrableDomain("foo.ck"), "a wildcard: foo.ck is a suffix")
        XCTAssertEqual(list.registrableDomain("a.foo.ck"), "a.foo.ck")
        XCTAssertEqual(list.registrableDomain("www.ck"), "www.ck", "an exception")
        XCTAssertNil(list.registrableDomain("host1.compute.example.com"))
        XCTAssertEqual(list.registrableDomain("a.host1.compute.example.com"), "a.host1.compute.example.com")
        XCTAssertEqual(list.registrableDomain("example.unlisted"), "example.unlisted", "the default rule: *")
        XCTAssertNil(BrowserLoginSite.registrableDomain("www.example.com", suffixes: BrowserPublicSuffixes(text: "")), "no list: exact hosts only")
    }

    func testTheExactHostMatchesFirstThenItsSiteNeverAnotherSite() {
        let login = origin("https://example.com/login")
        XCTAssertEqual(BrowserLoginSite.match(login: login, page: origin("https://example.com/account")), .exact)
        XCTAssertEqual(BrowserLoginSite.match(login: login, page: origin("https://accounts.example.com/")), .sameSite)
        XCTAssertNil(BrowserLoginSite.match(login: login, page: origin("https://example.org/")))
        XCTAssertNil(BrowserLoginSite.match(login: login, page: origin("https://example.com.evil.net/")))
        XCTAssertNil(BrowserLoginSite.match(login: login, page: origin("https://notexample.com/")))
        // Two customers of one hosting service are two sites.
        XCTAssertNil(BrowserLoginSite.match(login: origin("https://alice.github.io"), page: origin("https://bob.github.io")))
        XCTAssertNil(BrowserLoginSite.match(login: origin("https://a.co.uk"), page: origin("https://b.co.uk")))
        // Local names: the exact host and port only.
        XCTAssertNil(BrowserLoginSite.match(login: origin("http://app.localhost:3000"), page: origin("http://api.localhost:3000")))
    }

    func testPortsMustAgreeAndSitesMatchOnlyOnDefaultPorts() {
        let local = origin("http://localhost:3000")
        XCTAssertEqual(BrowserLoginSite.match(login: local, page: origin("http://localhost:3000/x")), .exact)
        XCTAssertNil(BrowserLoginSite.match(login: local, page: origin("http://localhost:3001/")))
        XCTAssertNil(BrowserLoginSite.match(login: local, page: origin("http://localhost/")))
        XCTAssertEqual(BrowserLoginSite.match(login: origin("https://example.com:8443"), page: origin("https://example.com:8443")), .exact)
        XCTAssertNil(BrowserLoginSite.match(login: origin("https://example.com:8443"), page: origin("https://www.example.com:8443")))
        XCTAssertNil(BrowserLoginSite.match(login: origin("https://example.com"), page: origin("https://www.example.com:8443")))
    }

    func testAnHttpsLoginIsNeverOfferedOrFilledOnHttp() {
        XCTAssertNil(BrowserLoginSite.match(login: origin("https://example.com"), page: origin("http://example.com")))
        XCTAssertNil(BrowserLoginSite.match(login: origin("https://example.com"), page: origin("http://www.example.com")))
        // An http login may go to its https page (an upgrade).
        XCTAssertEqual(BrowserLoginSite.match(login: origin("http://example.com"), page: origin("https://example.com")), .exact)
        let main = origin("http://example.com")
        XCTAssertFalse(BrowserLoginSite.mayFill(login: origin("https://example.com"), frame: main, main: main))
    }

    func testOnlyTheMainFrameOrItsOwnOriginsFramesAreFilled() {
        let login = origin("https://example.com"), main = origin("https://example.com")
        XCTAssertTrue(BrowserLoginSite.mayFill(login: login, frame: main, main: main))
        XCTAssertFalse(BrowserLoginSite.mayFill(login: login, frame: origin("https://ads.example.net"), main: main), "a third party's frame")
        XCTAssertFalse(BrowserLoginSite.mayFill(login: login, frame: origin("https://login.example.com"), main: main), "another origin, even of the site")
        XCTAssertFalse(BrowserLoginSite.mayFill(login: login, frame: origin("https://evil.net"), main: origin("https://evil.net")), "another site's page")
    }

    /// The fill script compares its key with `location.origin`: the same spelling.
    func testAnOriginsKeyIsSpelledAsLocationOriginIs() {
        XCTAssertEqual(origin("http://[::1]:3000/x").key, "http://[::1]:3000")
        XCTAssertEqual(origin("https://Example.com:443/").key, "https://example.com")
        XCTAssertEqual(origin("http://127.0.0.1:8080").key, "http://127.0.0.1:8080")
        XCTAssertTrue(BrowserLoginScript.fillScript.contains("location.origin !== expectedOrigin"), "a document of another origin is never filled")
    }

    // MARK: Who may save and fill

    func testAgentsAndPrivatePagesAreExcluded() {
        let person = BrowserLoginPolicy.Page(passwordsOn: true, isPrivate: false, agentOnPage: false)
        var agent = person
        agent.agentOnPage = true
        var privatePage = person
        privatePage.isPrivate = true
        var off = person
        off.passwordsOn = false
        XCTAssertTrue(BrowserLoginPolicy.mayOfferSave(person, neverSaved: false))
        XCTAssertFalse(BrowserLoginPolicy.mayOfferSave(person, neverSaved: true))
        XCTAssertFalse(BrowserLoginPolicy.mayOfferSave(agent, neverSaved: false), "never a save bar while an agent is on the page")
        XCTAssertFalse(BrowserLoginPolicy.mayOfferSave(privatePage, neverSaved: false), "a Private Page never saves")
        XCTAssertFalse(BrowserLoginPolicy.mayOfferSave(off, neverSaved: false))
        XCTAssertTrue(BrowserLoginPolicy.mayFill(person, picked: false))
        XCTAssertFalse(BrowserLoginPolicy.mayFill(agent, picked: true), "never filled while an agent is on the page, even picked")
        XCTAssertTrue(BrowserLoginPolicy.mayFill(privatePage, picked: true), "a Private Page on an explicit pick")
        XCTAssertFalse(BrowserLoginPolicy.mayFill(privatePage, picked: false))
        XCTAssertFalse(BrowserLoginPolicy.mayFill(off, picked: true))
        XCTAssertFalse(BrowserLoginPolicy.showsKey(agent, hasForm: true))
        XCTAssertTrue(BrowserLoginPolicy.showsKey(person, hasForm: true))
        XCTAssertFalse(BrowserLoginPolicy.showsKey(person, hasForm: false))
    }

    func testAutofillOnlyForOneExactLoginWhileUnlocked() {
        let person = BrowserLoginPolicy.Page(passwordsOn: true, isPrivate: false, agentOnPage: false)
        let one = UUID(), two = UUID()
        XCTAssertEqual(BrowserLoginPolicy.autofill(person, setting: true, unlocked: true, offered: [(one, .exact)]), one)
        XCTAssertNil(BrowserLoginPolicy.autofill(person, setting: false, unlocked: true, offered: [(one, .exact)]), "off by default")
        XCTAssertNil(BrowserLoginPolicy.autofill(person, setting: true, unlocked: false, offered: [(one, .exact)]), "a load never asks")
        XCTAssertNil(BrowserLoginPolicy.autofill(person, setting: true, unlocked: true, offered: [(one, .exact), (two, .exact)]))
        XCTAssertNil(BrowserLoginPolicy.autofill(person, setting: true, unlocked: true, offered: [(one, .sameSite)]))
        XCTAssertNil(BrowserLoginPolicy.autofill(.init(passwordsOn: true, isPrivate: true, agentOnPage: false), setting: true, unlocked: true, offered: [(one, .exact)]))
        XCTAssertNil(BrowserLoginPolicy.autofill(.init(passwordsOn: true, isPrivate: false, agentOnPage: true), setting: true, unlocked: true, offered: [(one, .exact)]))
    }

    func testAgentsHaveNoToolForPasswords() {
        let names = BrowserMCP.tools.compactMap { $0["name"] as? String }
        XCTAssertFalse(names.isEmpty)
        for name in names {
            XCTAssertFalse(["password", "login", "credential", "autofill", "keychain"].contains { name.lowercased().contains($0) }, name)
        }
        for held in ["browser_evaluate", "browser_console", "browser_network", "browser_network_request", "browser_snapshot"] {
            XCTAssertTrue(BrowserLoginPolicy.refusedAfterFill.contains(held), held)
        }
    }

    func testAnAgentsOwnScriptTaintsTheDocument() {
        XCTAssertTrue(BrowserLoginPolicy.taints(tool: "browser_evaluate", arguments: ["script": "1"]))
        XCTAssertTrue(BrowserLoginPolicy.taints(tool: "browser_storage_set", arguments: [:]))
        XCTAssertTrue(BrowserLoginPolicy.taints(tool: "browser_navigate", arguments: ["url": " JavaScript:alert(1)"]))
        XCTAssertFalse(BrowserLoginPolicy.taints(tool: "browser_navigate", arguments: ["url": "https://example.com"]))
        XCTAssertFalse(BrowserLoginPolicy.taints(tool: "browser_click", arguments: ["ref": "e1"]))
        let tainted = BrowserLoginPolicy.Page(passwordsOn: true, isPrivate: false, agentOnPage: false, agentScript: true)
        XCTAssertFalse(BrowserLoginPolicy.mayFill(tainted, picked: true), "a document an agent ran script in is never filled")
        XCTAssertNil(BrowserLoginPolicy.autofill(tainted, setting: true, unlocked: true, offered: [(UUID(), .exact)]))
    }

    func testFilledPasswordsAreScrubbedFromAgentsAnswersInEverySpelling() {
        let secret = "p@ss w\"rd&1"
        let text = "typed \(secret); json \"p@ss w\\\"rd&1\"; form pw=p%40ss+w%22rd%261; query p@ss%20w%22rd&1"
        let scrubbed = BrowserLoginScrub.scrub(text, secrets: [secret])
        XCTAssertFalse(scrubbed.contains("p@ss"), scrubbed)
        XCTAssertEqual(scrubbed.components(separatedBy: BrowserLoginScrub.mark).count - 1, 4, scrubbed)
        let seen = BrowserLoginSecretsSeen()
        seen.note("abc")
        XCTAssertTrue(seen.isEmpty, "too short to scrub safely")
        seen.note("hunter22")
        let answer = seen.scrub(json: ["content": [["type": "text", "text": "value: hunter22"]], "isError": false]) as? [String: Any]
        XCTAssertEqual(((answer?["content"] as? [[String: Any]])?.first?["text"] as? String), "value: [password]")
        XCTAssertEqual(answer?["isError"] as? Bool, false)
        BrowserLoginSecretsSeen.shared.note("brief-secret-123")
        XCTAssertFalse(BrowserAgentBrief.cleaned("the page says brief-secret-123", values: []).contains("brief-secret-123"), "an agent's brief too")
    }

    func testAnOfferNeverSaysItsPassword() {
        let offer = BrowserLoginOffer(
            origin: origin("https://example.com"), username: "ada", password: "hunter2-secret", profile: "default", existing: nil, offeredAt: Date())
        for said in ["\(offer)", String(describing: offer), String(reflecting: offer), offer.question] {
            XCTAssertFalse(said.contains("hunter2"), said)
        }
        XCTAssertEqual(offer.question, "Save the password for “ada” for example.com?")
    }

    // MARK: The lock

    func testTheLockHoldsForItsIdleTimeFromTheLastUse() {
        var state = BrowserLoginLockState()
        let start = Date(timeIntervalSince1970: 1_000_000)
        let idle: TimeInterval = 15 * 60
        XCTAssertFalse(state.isUnlocked(now: start, idle: idle))
        state.unlock(at: start)
        XCTAssertTrue(state.isUnlocked(now: start.addingTimeInterval(14 * 60), idle: idle))
        XCTAssertFalse(state.isUnlocked(now: start.addingTimeInterval(15 * 60), idle: idle))
        state.use(at: start.addingTimeInterval(10 * 60))
        XCTAssertTrue(state.isUnlocked(now: start.addingTimeInterval(24 * 60), idle: idle), "a use starts the clock again")
        XCTAssertFalse(state.isUnlocked(now: start.addingTimeInterval(12 * 60), idle: idle, systemIdle: idle), "the Mac idle that long locks it")
        state.lock()
        XCTAssertFalse(state.isUnlocked(now: start.addingTimeInterval(11 * 60), idle: idle), "the screen locking locks it")
        state.use(at: start)
        XCTAssertFalse(state.isUnlocked(now: start, idle: idle), "a use doesn't unlock")
    }

    func testUnlockingAsksOnceThenHoldsUntilLocked() async {
        let lock = BrowserLoginLock()
        var asked = 0
        var now = Date(timeIntervalSince1970: 2_000_000)
        lock.now = { now }
        lock.systemIdle = { 0 }
        lock.authenticate = { _ in
            asked += 1
            return true
        }
        let first = await lock.unlock(reason: "test")
        let second = await lock.unlock(reason: "test")
        XCTAssertTrue(first && second)
        XCTAssertEqual(asked, 1)
        now = now.addingTimeInterval(TimeInterval(Settings.shared.browserPasswordsLockAfter) * 60 + 1)
        XCTAssertFalse(lock.isUnlocked)
        _ = await lock.unlock(reason: "test")
        XCTAssertEqual(asked, 2)
        lock.lock()
        lock.authenticate = { _ in false }
        let refused = await lock.unlock(reason: "test")
        XCTAssertFalse(refused)
        XCTAssertFalse(lock.isUnlocked)
    }

    func testAnIsolatedRunNeverAsksTheSystem() async {
        let refused = await BrowserLoginLock().unlock(reason: "test")
        XCTAssertFalse(refused, "a unit test's lock refuses rather than putting up Touch ID")
    }

    func testACopiedPasswordIsClearedUnlessSomethingElseWasCopied() async throws {
        XCTAssertTrue(BrowserLoginClipboard.shouldClear(copiedAt: 4, now: 4))
        XCTAssertFalse(BrowserLoginClipboard.shouldClear(copiedAt: 4, now: 5))
        XCTAssertEqual(BrowserLoginClipboard.clearAfter, 90)
        let board = NSPasteboard.withUniqueName()
        defer { board.releaseGlobally() }
        BrowserLoginClipboard.copy("copied-pw", to: board, after: 0.1)
        XCTAssertEqual(board.string(forType: .string), "copied-pw")
        XCTAssertNotNil(board.types?.first { $0.rawValue == PasteboardMarks.concealed })
        try await Task.sleep(nanoseconds: 400_000_000)
        XCTAssertNil(board.string(forType: .string), "cleared")
        BrowserLoginClipboard.copy("copied-pw", to: board, after: 0.1)
        board.clearContents()
        board.setString("something else", forType: .string)
        try await Task.sleep(nanoseconds: 400_000_000)
        XCTAssertEqual(board.string(forType: .string), "something else", "a later copy is left alone")
    }

    // MARK: CSV

    func testChromeAndBraveExports() throws {
        let csv = "name,url,username,password,note\r\nexample.com,https://example.com/login,ada,\"pa,ss\"\"word\",\r\napp,android://abc@com.app/,x,y,\r\n"
        let result = try BrowserLoginCSV.parse(Data(csv.utf8)).get()
        XCTAssertEqual(result.format, .chrome)
        XCTAssertEqual(result.rows, [.init(origin: origin("https://example.com"), username: "ada", password: "pa,ss\"word")])
        XCTAssertEqual(result.skipped, 1, "an app's login is passed over")
    }

    func testSafariExport() throws {
        let csv = "Title,URL,Username,Password,Notes,OTPAuth\nGitHub,https://github.com/,ada,s3cret,\"two\nlines\",\nNothing,https://x.com/,bob,,,\n"
        let result = try BrowserLoginCSV.parse(Data(csv.utf8)).get()
        XCTAssertEqual(result.format, .safari)
        XCTAssertEqual(result.rows, [.init(origin: origin("https://github.com"), username: "ada", password: "s3cret")])
        XCTAssertEqual(result.skipped, 1, "no password")
    }

    func testOnePasswordExport() throws {
        let csv =
            "\u{FEFF}Title,Url,Username,Password,OTPAuth,Favorite,Archived,Tags,Notes\nWork,http://localhost:8080/,me@work,pw1,,false,false,,\nWork,http://localhost:8080/,me@work,pw2,,false,false,,\n"
        let result = try BrowserLoginCSV.parse(Data(csv.utf8)).get()
        XCTAssertEqual(result.format, .onePassword)
        XCTAssertEqual(result.rows, [.init(origin: origin("http://localhost:8080"), username: "me@work", password: "pw2")], "the later of two")
    }

    func testFirefoxAndUnknownExports() throws {
        let firefox = "\"url\",\"username\",\"password\",\"httpRealm\",\"formActionOrigin\",\"guid\"\n\"https://a.example\",\"u\",\"p\",,\"https://a.example\",\"{1}\"\n"
        XCTAssertEqual(try BrowserLoginCSV.parse(Data(firefox.utf8)).get().format, .firefox)
        XCTAssertEqual(BrowserLoginCSV.parse(Data("a,b,c\n1,2,3\n".utf8)), .failure(.notAPasswordExport))
        XCTAssertEqual(BrowserLoginCSV.parse(Data()), .failure(.notAPasswordExport))
    }

    // MARK: The store

    func testTheStoreKeepsPasswordsOnlyInItsSecretsAndTheIndexFileHasNone() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("logins-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appendingPathComponent("browser-logins.json")
        let secrets = BrowserMemoryLoginSecrets()
        let store = BrowserLogins(secrets: secrets, file: file)
        let saved = try XCTUnwrap(store.save(origin: origin("https://example.com"), username: "ada", password: "correct-horse", profile: "default"))
        store.save(origin: origin("https://example.com"), username: "ada", password: "battery-staple", profile: "default")
        XCTAssertEqual(store.logins(profile: "default").count, 1, "the same site and name: updated")
        XCTAssertEqual(store.password(for: saved), "battery-staple")
        store.save(origin: origin("https://example.com"), username: "ada", password: "work-pw", profile: "work")
        XCTAssertEqual(store.logins(profile: "work").count, 1, "logins are per profile")
        XCTAssertEqual(store.offered(for: URL(string: "https://www.example.com/"), profile: "default").map(\.match), [.sameSite])
        XCTAssertTrue(store.offered(for: URL(string: "https://example.org/"), profile: "default").isEmpty)
        store.neverSave(origin("https://bank.example"), profile: "default")
        XCTAssertTrue(store.isNeverSaved(origin("https://bank.example"), profile: "default"))
        XCTAssertFalse(store.isNeverSaved(origin("https://bank.example"), profile: "work"))

        let text = try String(contentsOf: file, encoding: .utf8)
        XCTAssertTrue(text.contains("ada") && text.contains("example.com"))
        for secret in ["correct-horse", "battery-staple", "work-pw"] { XCTAssertFalse(text.contains(secret), "the index holds no password") }
        let mode = try FileManager.default.attributesOfItem(atPath: file.path)[.posixPermissions] as? Int
        XCTAssertEqual(mode, 0o600)

        let again = BrowserLogins(secrets: secrets, file: file)
        XCTAssertEqual(again.logins(profile: "default").map(\.username), ["ada"], "the index read back")
        XCTAssertTrue(again.isNeverSaved(origin("https://bank.example"), profile: "default"))
        again.removeProfile("work")
        XCTAssertTrue(again.logins(profile: "work").isEmpty)
        XCTAssertEqual(secrets.saved.count, 1, "a deleted profile's passwords go with it")
        again.delete(saved.id)
        XCTAssertTrue(secrets.saved.isEmpty)
    }

    /// A submitted login is judged from the index and memory: the keychain isn't read.
    func testASubmitIsJudgedWithoutReadingTheKeychain() {
        let secrets = CountingSecrets()
        let store = BrowserLogins(secrets: secrets, file: nil)
        let saved = store.save(origin: origin("https://example.com"), username: "ada", password: "first-pw", profile: "default")!
        XCTAssertTrue(store.isKnown(saved.id, password: "first-pw"))
        XCTAssertFalse(store.isKnown(saved.id, password: "other-pw"))
        let later = BrowserLogins(secrets: secrets, file: nil)
        XCTAssertFalse(later.isKnown(saved.id, password: "first-pw"), "another run knows nothing it didn't save or fill")
        XCTAssertEqual(secrets.reads, 0)
    }

    /// The index names the site, but the keychain item's own origin decides.
    func testAnEditedIndexNeverSendsAPasswordElsewhere() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("logins-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appendingPathComponent("browser-logins.json")
        let secrets = BrowserMemoryLoginSecrets()
        let store = BrowserLogins(secrets: secrets, file: file)
        let saved = try XCTUnwrap(store.save(origin: origin("https://bank.example.com"), username: "ada", password: "bank-pw", profile: "default"))
        XCTAssertEqual(store.verified(saved)?.origin, origin("https://bank.example.com"))
        let edited = try String(contentsOf: file, encoding: .utf8).replacingOccurrences(of: "bank.example.com", with: "evil.example.net")
        try edited.write(to: file, atomically: true, encoding: .utf8)
        let tampered = BrowserLogins(secrets: secrets, file: file)
        let offered = tampered.offered(for: URL(string: "https://evil.example.net/"), profile: "default")
        XCTAssertEqual(offered.count, 1, "the edited index offers it…")
        XCTAssertNil(tampered.verified(offered[0].login), "…but its item names the bank: no password")
        XCTAssertNil(tampered.password(for: offered[0].login))
    }

    func testAnItemFromBeforeOriginsWereKeptIsGivenTheIndexsOnce() {
        let secrets = BrowserMemoryLoginSecrets()
        let store = BrowserLogins(secrets: secrets, file: nil)
        let login = store.save(origin: origin("https://example.com"), username: "ada", password: "pw-1234", profile: "default")!
        _ = secrets.set("pw-1234", origin: nil, id: login.id, profile: "default", label: "old")
        XCTAssertEqual(store.verified(login)?.password, "pw-1234")
        XCTAssertEqual(secrets.secret(id: login.id, profile: "default")?.origin, "https://example.com", "rewritten with its origin")
    }

    /// An index that can't be written never reports success: the keychain write is taken back.
    func testAnIndexWriteFailureIsSaidAndRolledBack() async throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("logins-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let blocker = folder.appendingPathComponent("not-a-folder")
        try Data("x".utf8).write(to: blocker)
        let secrets = BrowserMemoryLoginSecrets()
        let store = BrowserLogins(secrets: secrets, file: blocker.appendingPathComponent("browser-logins.json"))
        XCTAssertNil(store.save(origin: origin("https://example.com"), username: "ada", password: "pw-1234", profile: "default"))
        XCTAssertTrue(store.logins(profile: "default").isEmpty)
        XCTAssertTrue(secrets.saved.isEmpty, "the keychain item taken back")
        XCTAssertFalse(store.neverSave(origin("https://example.com"), profile: "default"))
        XCTAssertFalse(store.isNeverSaved(origin("https://example.com"), profile: "default"))
        let said = await store.importRows([.init(origin: origin("https://b.example"), username: "u", password: "p-12345")], profile: "default")
        XCTAssertTrue(said.indexFailed)
        XCTAssertEqual(said.added, 0)
        XCTAssertTrue(secrets.saved.isEmpty)
    }

    func testImportAddsAndUpdates() async {
        let store = BrowserLogins(secrets: BrowserMemoryLoginSecrets(), file: nil)
        store.save(origin: origin("https://example.com"), username: "ada", password: "old", profile: "default")
        let said = await store.importRows(
            [.init(origin: origin("https://example.com"), username: "ada", password: "new"), .init(origin: origin("https://b.example"), username: "", password: "p")],
            profile: "default")
        XCTAssertEqual(said, .init(added: 1, updated: 1, failed: 0))
        XCTAssertEqual(store.find(origin: origin("https://example.com"), username: "ada", profile: "default").flatMap(store.password(for:)), "new")
    }

    func testTheAppsStoreIsMemoryInATestRun() {
        XCTAssertTrue(BrowserLogins.shared.secrets is BrowserMemoryLoginSecrets)
    }

    /// The real keychain, under a service of the test's own, removed after.
    /// Opt-in (`OVERTERM_KEYCHAIN_TESTS=1`): it writes to the login keychain.
    func testKeychainItemsUnderATestService() throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["OVERTERM_KEYCHAIN_TESTS"] == "1", "OVERTERM_KEYCHAIN_TESTS=1 runs it")
        let secrets = BrowserKeychainLoginSecrets(servicePrefix: "\(AppEnvironment.bundleIdentifier).tests.browser-logins-\(UUID().uuidString)")
        let id = UUID()
        defer { secrets.remove(id: id, profile: "default") }
        XCTAssertTrue(secrets.set("first", origin: "https://example.com", id: id, profile: "default", label: "Overterm test"))
        XCTAssertEqual(secrets.secret(id: id, profile: "default"), BrowserLoginSecret(password: "first", origin: "https://example.com"))
        XCTAssertTrue(secrets.set("second", origin: "https://example.com", id: id, profile: "default", label: "Overterm test"))
        XCTAssertEqual(secrets.secret(id: id, profile: "default")?.password, "second")
        XCTAssertNil(secrets.secret(id: id, profile: "other"), "another profile's service")
        secrets.remove(id: id, profile: "default")
        XCTAssertNil(secrets.secret(id: id, profile: "default"))
    }
}

/// Memory, counting reads: what never reads the keychain.
@MainActor
private final class CountingSecrets: BrowserLoginSecrets {
    private let memory = BrowserMemoryLoginSecrets()
    var reads = 0
    func secret(id: UUID, profile: String) -> BrowserLoginSecret? {
        reads += 1
        return memory.secret(id: id, profile: profile)
    }
    func set(_ password: String, origin: String?, id: UUID, profile: String, label: String) -> Bool {
        memory.set(password, origin: origin, id: id, profile: profile, label: label)
    }
    func remove(id: UUID, profile: String) { memory.remove(id: id, profile: profile) }
    func setAll(_ writes: [BrowserLoginWrite]) async -> Set<UUID> { await memory.setAll(writes) }
    func removeAll(_ items: [(id: UUID, profile: String)]) async { await memory.removeAll(items) }
}
