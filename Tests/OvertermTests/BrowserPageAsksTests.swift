import Foundation
import XCTest

@testable import Overterm

/// BROW-G1: what a page asks of the person, in words and rules.
@MainActor
final class BrowserPageAsksTests: XCTestCase {
    func testSiteNamesItsPortUnlessTheSchemes() {
        XCTAssertEqual(BrowserPageAsks.site(host: "localhost", port: 3000), "localhost:3000")
        XCTAssertEqual(BrowserPageAsks.site(host: "example.com", port: 443), "example.com")
        XCTAssertEqual(BrowserPageAsks.site(host: "example.com", port: 80), "example.com")
        XCTAssertEqual(BrowserPageAsks.site(host: "example.com", port: 0), "example.com")
    }

    func testSignInSaysItIsNeverSaved() {
        let plain = BrowserPageAsks.signIn(site: "localhost:8080", realm: "Admin", secure: false, failed: false)
        XCTAssertEqual(plain.title, "Sign in to localhost:8080")
        XCTAssertTrue(plain.detail.contains("“Admin”") && plain.detail.contains("without encryption") && plain.detail.contains("never saved"), plain.detail)
        let again = BrowserPageAsks.signIn(site: "example.com", realm: nil, secure: true, failed: true)
        XCTAssertTrue(again.detail.hasPrefix("That user name and password didn't work."), again.detail)
        XCTAssertFalse(again.detail.contains("encryption"))
    }

    func testCertificateErrorsAreOnlyTheCertificatesOwn() {
        XCTAssertTrue(BrowserPageAsks.isCertificateError(NSError(domain: NSURLErrorDomain, code: NSURLErrorServerCertificateUntrusted)))
        XCTAssertTrue(BrowserPageAsks.isCertificateError(NSError(domain: NSURLErrorDomain, code: NSURLErrorServerCertificateHasUnknownRoot)))
        XCTAssertFalse(BrowserPageAsks.isCertificateError(NSError(domain: NSURLErrorDomain, code: NSURLErrorSecureConnectionFailed)))
        XCTAssertFalse(BrowserPageAsks.isCertificateError(NSError(domain: NSURLErrorDomain, code: NSURLErrorCannotConnectToHost)))
        XCTAssertFalse(BrowserPageAsks.isCertificateError(NSError(domain: "WebKitErrorDomain", code: NSURLErrorServerCertificateUntrusted)))
    }

    func testOnlyThisMacsServersMayBePassed() {
        XCTAssertTrue(BrowserPageAsks.offersProceed(URL(string: "https://localhost:8443/")!))
        XCTAssertTrue(BrowserPageAsks.offersProceed(URL(string: "https://192.168.1.20/")!))
        XCTAssertTrue(BrowserPageAsks.offersProceed(URL(string: "https://shop.test/")!))
        XCTAssertFalse(BrowserPageAsks.offersProceed(URL(string: "https://example.com/")!), "a site elsewhere is never offered")
        XCTAssertFalse(BrowserPageAsks.offersProceed(URL(string: "http://localhost:8443/")!), "no certificate over plain http")
    }

    func testAPassedServerIsThatServerAloneAndForgotten() {
        BrowserPageAsks.forgetPassed()
        defer { BrowserPageAsks.forgetPassed() }
        BrowserPageAsks.passCertificate(of: URL(string: "https://LocalHost:8443/app")!)
        BrowserPageAsks.passCertificate(of: URL(string: "https://example.com/")!)
        XCTAssertTrue(BrowserPageAsks.isPassed(host: "localhost", port: 8443))
        XCTAssertFalse(BrowserPageAsks.isPassed(host: "localhost", port: 9443), "another port is another server")
        XCTAssertFalse(BrowserPageAsks.isPassed(host: "example.com", port: 443), "a site elsewhere is never passed")
        BrowserPageAsks.forgetPassed()
        XCTAssertFalse(BrowserPageAsks.isPassed(host: "localhost", port: 8443))
    }

    func testWhatIsDownloaded() {
        XCTAssertTrue(BrowserPageAsks.downloads(canShow: false, disposition: nil))
        XCTAssertTrue(BrowserPageAsks.downloads(canShow: true, disposition: "attachment; filename=\"a.csv\""))
        XCTAssertTrue(BrowserPageAsks.downloads(canShow: true, disposition: " Attachment"))
        XCTAssertFalse(BrowserPageAsks.downloads(canShow: true, disposition: "inline"))
        XCTAssertFalse(BrowserPageAsks.downloads(canShow: true, disposition: nil))
    }

    func testDownloadNameHasNoFolder() {
        XCTAssertEqual(BrowserPageAsks.downloadName("report.csv"), "report.csv")
        XCTAssertEqual(BrowserPageAsks.downloadName("../../etc/passwd"), "passwd")
        XCTAssertEqual(BrowserPageAsks.downloadName(".hidden"), "hidden")
        XCTAssertEqual(BrowserPageAsks.downloadName("  "), "download")
        XCTAssertEqual(BrowserPageAsks.downloadName(""), "download")
    }
}
