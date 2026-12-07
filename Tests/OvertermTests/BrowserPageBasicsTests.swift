import Foundation
import XCTest

@testable import Overterm

/// Browser plan, Stage 2: the pure parts of a page's basics — the trust
/// decision and its page, a download's name and marks, the password
/// sheet's model, the camera question, what an agent is told.
@MainActor
final class BrowserPageBasicsTests: XCTestCase {
    // MARK: Certificates

    func testProceedIsOfferedOnlyForLocalAddressesNotNamedProduction() {
        for host in ["localhost", "127.0.0.1", "app.localhost", "web.test", "printer.local", "10.1.2.3", "172.20.0.1", "192.168.1.20", "::1", "[::1]", "fd12::1"] {
            XCTAssertEqual(BrowserTrust.offer(for: .init(host: host, port: 8443)), .proceed, host)
        }
        for host in ["example.com", "8.8.8.8", "172.32.0.1", "192.169.0.1", "localhost.example.com", "test", "2001:db8::1"] {
            XCTAssertEqual(BrowserTrust.offer(for: .init(host: host, port: 443)), .notLocal, host)
        }
        for host in ["prod.localhost", "api-prod.test", "live.local"] {
            XCTAssertEqual(BrowserTrust.offer(for: .init(host: host, port: 443)), .production, host)
        }
    }

    func testATrustExceptionHoldsForItsHostPortAndCertificateOnly() {
        let target = BrowserTrust.Target(host: "LocalHost", port: 8443)
        let exceptions = [BrowserTrust.Target(host: "localhost", port: 8443): Set(["abc"])]
        XCTAssertEqual(BrowserTrust.decide(target: target, fingerprint: "abc", exceptions: exceptions), .useTrust)
        XCTAssertEqual(BrowserTrust.decide(target: target, fingerprint: "other", exceptions: exceptions), .systemDefault, "another certificate asks again")
        XCTAssertEqual(BrowserTrust.decide(target: .init(host: "localhost", port: 9443), fingerprint: "abc", exceptions: exceptions), .systemDefault)
        XCTAssertEqual(BrowserTrust.decide(target: target, fingerprint: "", exceptions: [target: [""]]), .systemDefault)
        XCTAssertEqual(BrowserTrust.decide(target: target, fingerprint: "abc", exceptions: [:]), .systemDefault)
    }

    func testTheRunsExceptionsRefuseAnythingNotOffered() {
        let store = BrowserTrustExceptions.shared
        store.forgetAll()
        defer { store.forgetAll() }
        store.allow(.init(host: "example.com", port: 443), fingerprint: "abc")
        store.allow(.init(host: "prod.localhost", port: 443), fingerprint: "abc")
        store.allow(.init(host: "localhost", port: 443), fingerprint: "")
        XCTAssertTrue(store.allowed.isEmpty)
        store.allow(.init(host: "localhost", port: 8443), fingerprint: "abc")
        XCTAssertEqual(store.allowed.count, 1)
    }

    func testTheCertificatePageOffersProceedOnlyWhereAllowedAndEscapesTheHost() {
        let local = BrowserTrust.errorPage(target: .init(host: "localhost", port: 8443), reason: "bad <cert>", offer: .proceed, nonce: "n-1")
        XCTAssertTrue(local.contains("Proceed to localhost:8443"))
        XCTAssertTrue(local.contains("Show Certificate"))
        XCTAssertTrue(local.contains("\"n-1\""))
        XCTAssertTrue(local.contains("bad &lt;cert&gt;"))
        let remote = BrowserTrust.errorPage(target: .init(host: "x<script>.com", port: 443), reason: "r", offer: .notLocal, nonce: "n")
        XCTAssertFalse(remote.contains("id=proceed"))
        XCTAssertFalse(remote.contains("x<script>"))
        XCTAssertTrue(remote.contains("Open it in Safari"))
        XCTAssertTrue(BrowserTrust.errorPage(target: .init(host: "prod.test", port: 443), reason: "r", offer: .production, nonce: "n").contains("reads as production"))
    }

    func testCertificateErrorsAreTheTrustOnes() {
        XCTAssertTrue(BrowserTrust.isCertificateError(NSError(domain: NSURLErrorDomain, code: NSURLErrorServerCertificateUntrusted)))
        XCTAssertTrue(BrowserTrust.isCertificateError(NSError(domain: NSURLErrorDomain, code: NSURLErrorServerCertificateHasBadDate)))
        XCTAssertFalse(BrowserTrust.isCertificateError(NSError(domain: NSURLErrorDomain, code: NSURLErrorCannotConnectToHost)))
        XCTAssertFalse(BrowserTrust.isCertificateError(NSError(domain: "WebKitErrorDomain", code: NSURLErrorServerCertificateUntrusted)))
    }

    // MARK: Downloads

    func testADownloadsNameIsMadeSafe() {
        XCTAssertEqual(BrowserDownloadNaming.safeName("../../etc/passwd"), "passwd")
        XCTAssertEqual(BrowserDownloadNaming.safeName("C:\\Users\\a\\report.pdf"), "report.pdf")
        XCTAssertEqual(BrowserDownloadNaming.safeName(".zshrc"), "zshrc")
        XCTAssertEqual(BrowserDownloadNaming.safeName("  -rf.txt "), "rf.txt")
        XCTAssertEqual(BrowserDownloadNaming.safeName("invoice\u{202E}fdp.exe"), "invoicefdp.exe")
        XCTAssertEqual(BrowserDownloadNaming.safeName("a\u{0}b\nc.txt"), "abc.txt")
        XCTAssertEqual(BrowserDownloadNaming.safeName("", fallback: URL(string: "http://x/files/data.csv")), "data.csv")
        XCTAssertEqual(BrowserDownloadNaming.safeName("...", fallback: URL(string: "http://x/")), "download")
        XCTAssertEqual(BrowserDownloadNaming.safeName(""), "download")
        let long = BrowserDownloadNaming.safeName(String(repeating: "a", count: 400) + ".tar.gz")
        XCTAssertEqual(long.count, BrowserDownloadNaming.nameLimit)
        XCTAssertTrue(long.hasSuffix(".gz"))
    }

    func testASecondDownloadOfOneNameIsNumberedTheFindersWay() {
        let folder = URL(fileURLWithPath: "/tmp/dl")
        var taken: Set<String> = []
        func next(_ name: String) -> String {
            let url = BrowserDownloadNaming.unique(name, in: folder) { taken.contains($0.lastPathComponent) }
            taken.insert(url.lastPathComponent)
            return url.lastPathComponent
        }
        XCTAssertEqual(next("report.csv"), "report.csv")
        XCTAssertEqual(next("report.csv"), "report 2.csv")
        XCTAssertEqual(next("report.csv"), "report 3.csv")
        XCTAssertEqual(next("README"), "README")
        XCTAssertEqual(next("README"), "README 2")
        XCTAssertEqual(next("a.tar.gz"), "a.tar.gz")
        XCTAssertEqual(next("a.tar.gz"), "a.tar 2.gz")
    }

    func testAnAttachmentIsSaidByContentDisposition() {
        XCTAssertTrue(BrowserDownloadNaming.isAttachment(["Content-Disposition": "attachment; filename=\"a.csv\""]))
        XCTAssertTrue(BrowserDownloadNaming.isAttachment(["content-disposition": " Attachment"]))
        XCTAssertFalse(BrowserDownloadNaming.isAttachment(["Content-Disposition": "inline"]))
        XCTAssertFalse(BrowserDownloadNaming.isAttachment(["Content-Type": "text/csv"]))
    }

    func testADownloadIsMarkedQuarantinedAsAWebDownload() {
        let marks = BrowserDownloadNaming.quarantine(source: URL(string: "https://example.com/a.zip"), page: URL(string: "https://example.com/"))
        XCTAssertEqual(marks[kLSQuarantineAgentNameKey as String] as? String, "Overterm")
        XCTAssertEqual(marks[kLSQuarantineTypeKey as String] as? String, kLSQuarantineTypeWebDownload as String)
        XCTAssertEqual(marks[kLSQuarantineDataURLKey as String] as? URL, URL(string: "https://example.com/a.zip"))
        XCTAssertEqual(marks[kLSQuarantineOriginURLKey as String] as? URL, URL(string: "https://example.com/"))
        // A data: address can be the whole file: never kept in the mark.
        let inline = BrowserDownloadNaming.quarantine(source: URL(string: "data:text/plain,secret"), page: nil)
        XCTAssertNil(inline[kLSQuarantineDataURLKey as String])
        XCTAssertNotNil(inline[kLSQuarantineTypeKey as String])
    }

    // MARK: Passwords

    func testThePasswordSheetSaysWhereWhatAndWhetherItIsSentReadable() {
        let plain = BrowserAuthRequest(host: "127.0.0.1", port: 8080, secure: false, realm: "Admin", scheme: .basic, failures: 0)
        XCTAssertEqual(plain.title, "Log in to 127.0.0.1:8080")
        XCTAssertTrue(plain.message.contains("“Admin”"))
        XCTAssertTrue(plain.warning?.contains("isn't encrypted") == true)
        XCTAssertFalse(plain.givesUp)
        let tls = BrowserAuthRequest(host: "example.com", port: 443, secure: true, realm: nil, scheme: .basic, failures: 0)
        XCTAssertEqual(tls.title, "Log in to example.com")
        XCTAssertNil(tls.warning)
        let digest = BrowserAuthRequest(host: "h", port: 80, secure: false, realm: "r", scheme: .digest, failures: 0)
        XCTAssertNil(digest.warning, "Digest never sends the password itself")
        let wrong = BrowserAuthRequest(host: "h", port: 80, secure: true, realm: "r", scheme: .basic, failures: 1)
        XCTAssertTrue(wrong.warning?.contains("wrong") == true)
        XCTAssertTrue(BrowserAuthRequest(host: "h", port: 80, secure: true, realm: "r", scheme: .basic, failures: 3).givesUp)
        XCTAssertNotEqual(plain.key, BrowserAuthRequest(host: "127.0.0.1", port: 8080, secure: false, realm: "Other", scheme: .basic, failures: 0).key)
        XCTAssertNotEqual(plain.key, BrowserAuthRequest(host: "127.0.0.1", port: 8080, secure: true, realm: "Admin", scheme: .basic, failures: 0).key)
        XCTAssertEqual(BrowserAuthRequest(host: "h", port: 1, secure: true, realm: String(repeating: "r", count: 500), scheme: .basic, failures: 0).realm?.count, 120)
    }

    func testAProtectionSpaceIsReadIntoTheSheetsModel() {
        let space = URLProtectionSpace(host: "intranet", port: 8080, protocol: "http", realm: "Team", authenticationMethod: NSURLAuthenticationMethodHTTPDigest)
        let request = BrowserAuthRequest(space, failures: 2)
        XCTAssertEqual(request.scheme, .digest)
        XCTAssertFalse(request.secure)
        XCTAssertEqual(request.failures, 2)
        let ntlm = URLProtectionSpace(host: "h", port: 443, protocol: "https", realm: nil, authenticationMethod: NSURLAuthenticationMethodNTLM)
        XCTAssertEqual(BrowserAuthRequest(ntlm, failures: 0).scheme, .other, "left to the system")
    }

    func testPasswordsReachNoKeychainOrDiskInATestRunAndOnlyWhenTicked() {
        XCTAssertTrue(BrowserPasswords.store is BrowserMemoryPasswords, "an isolated run never reaches the user's keychain")
        let store = BrowserMemoryPasswords()
        XCTAssertNil(store.credential(for: "k"))
        store.save(user: "ada", password: "lovelace", for: "k")
        XCTAssertEqual(store.credential(for: "k")?.password, "lovelace")
        store.remove("k")
        XCTAssertNil(store.credential(for: "k"))
        XCTAssertTrue(AppEnvironment.isIsolated)
        XCTAssertTrue(BrowserClientIdentities.available(issuers: nil).isEmpty, "no keychain identities read in a test run")
    }

    // MARK: Questions

    func testTheCameraIsAskedPerOriginAndDevice() {
        let camera = BrowserMediaRequest(scheme: "https", host: "meet.example", port: 443, device: .camera)
        XCTAssertEqual(camera.origin, "https://meet.example")
        XCTAssertEqual(camera.question, "Allow “meet.example” to use your camera?")
        let local = BrowserMediaRequest(scheme: "http", host: "127.0.0.1", port: 5173, device: .both)
        XCTAssertEqual(local.origin, "http://127.0.0.1:5173")
        XCTAssertTrue(local.question.contains("camera and microphone"))
        XCTAssertNotEqual(camera.key, BrowserMediaRequest(scheme: "https", host: "meet.example", port: 443, device: .microphone).key)
        let grants = BrowserMediaGrants.shared
        grants.forgetAll()
        defer { grants.forgetAll() }
        XCTAssertNil(grants.answer(for: camera))
        grants.remember(camera, granted: false)
        XCTAssertEqual(grants.answer(for: camera), false)
        XCTAssertNil(grants.answer(for: local))
    }

    func testEveryDialogTellsAnAgentOnlyThePersonAnswersIt() {
        let kinds: [BrowserPageDialog.Kind] = [
            .alert, .confirm, .prompt(defaultText: ""), .files(multiple: true, folders: false), .agentDownload(name: "a.zip"),
            .proceedTrust(.init(host: "localhost", port: 8443)), .identity(count: 2),
            .password(BrowserAuthRequest(host: "h", port: 80, secure: false, realm: nil, scheme: .basic, failures: 0)),
            .media(BrowserMediaRequest(scheme: "http", host: "h", port: 80, device: .microphone)),
        ]
        for kind in kinds {
            let dialog = BrowserPageDialog(kind: kind, host: "127.0.0.1", message: "Delete it?")
            switch kind {
            case .alert, .confirm, .prompt:
                // Stage 9: the page's own dialogs an agent may answer.
                XCTAssertTrue(dialog.agentSentence.contains("browser_dialog") && dialog.agentSentence.contains("Delete it?"), "\(kind)")
            default:
                XCTAssertTrue(dialog.agentSentence.contains("agents can't answer it"), "\(kind)")
            }
            XCTAssertFalse(dialog.title.isEmpty)
            XCTAssertFalse(dialog.buttons.isEmpty)
        }
        XCTAssertEqual(BrowserPageDialog(kind: .confirm, host: "h", message: "x").buttons, ["OK", "Cancel"])
        XCTAssertEqual(BrowserPageDialog(kind: .alert, host: "", message: String(repeating: "m", count: 5000)).message.count, BrowserPageDialog.messageLimit)
        XCTAssertEqual(BrowserPageDialog(kind: .alert, host: "app.test", message: "hi").title, "“app.test” says")
        XCTAssertTrue(BrowserDialogAnswer.ok.accepted)
        XCTAssertFalse(BrowserDialogAnswer.cancel.accepted)
    }

    // MARK: The file chooser

    func testAPagesFileChooserOpensAtItsTabsFolder() {
        let workspace = BrowserWorkspace()
        let checkout = URL(fileURLWithPath: "/tmp/overterm-checkout", isDirectory: true)
        workspace.fileFolder = { checkout }
        let page = workspace.newPage(nil, select: false)
        XCTAssertEqual(page.fileFolder(), checkout, "a page asks its workspace, so a tab moved to another checkout opens there")
        workspace.fileFolder = { nil }
        XCTAssertNil(page.fileFolder())
    }
}
