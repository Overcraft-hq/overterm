import Foundation
import Security
import WebKit
import XCTest

@testable import Overterm
@testable import OvertermE2E

/// Browser plan, Stage 2: a client certificate the person chose and a
/// server certificate they proceeded past are kept for this run only —
/// nothing of either reaches the support folder, the defaults, the URL
/// loading system's credential store or the keychain. The identity is the
/// E2E scenario's, imported in memory only.
@MainActor
final class BrowserCertificateMemoryTests: XCTestCase {
    func testAChosenClientCertificateAndAProceededServerCertificateAreNeverWritten() throws {
        let identity = try XCTUnwrap(E2ERunner.selfSignedIdentity(), "the scenario's certificate imports in memory")
        var certificate: SecCertificate?
        XCTAssertEqual(SecIdentityCopyCertificate(identity, &certificate), errSecSuccess)
        let leaf = try XCTUnwrap(certificate)
        var key: SecKey?
        XCTAssertEqual(SecIdentityCopyPrivateKey(identity, &key), errSecSuccess)
        let der = SecCertificateCopyData(leaf) as Data
        var made: SecTrust?
        XCTAssertEqual(SecTrustCreateWithCertificates(leaf, SecPolicyCreateSSL(true, "localhost" as CFString), &made), errSecSuccess)
        let trust = try XCTUnwrap(made)
        let fingerprint = BrowserTrust.fingerprint(trust)
        XCTAssertFalse(fingerprint.isEmpty)

        // Names no other test uses, so a match anywhere is this test's.
        let mark = UUID().uuidString.lowercased().prefix(8)
        let clientTarget = BrowserTrust.Target(host: "client-\(mark).localhost", port: 8443)
        let serverTarget = BrowserTrust.Target(host: "server-\(mark).localhost", port: 9443)
        defer { BrowserTrustExceptions.shared.forgetAll() }

        let session = BrowserSession()
        defer { session.close() }

        // The client certificate: chosen, then handed to WebKit for the
        // session only when the server asks again.
        BrowserClientIdentities.shared.choose(identity, for: clientTarget)
        let space = URLProtectionSpace(
            host: clientTarget.host, port: clientTarget.port, protocol: NSURLProtectionSpaceHTTPS, realm: nil,
            authenticationMethod: NSURLAuthenticationMethodClientCertificate)
        let challenge = URLAuthenticationChallenge(
            protectionSpace: space, proposedCredential: nil, previousFailureCount: 0, failureResponse: nil, error: nil, sender: NoSender())
        var given: (URLSession.AuthChallengeDisposition, URLCredential?)?
        session.webView(session.webView, didReceive: challenge) { disposition, credential in given = (disposition, credential) }
        XCTAssertEqual(given?.0, .useCredential)
        XCTAssertEqual(given?.1?.persistence, .forSession, "a client certificate is never a permanent credential")
        XCTAssertNotNil(given?.1?.identity)

        // The server certificate: its page's Proceed, asked, answered yes.
        session.trustPage = BrowserSession.TrustFailure(target: serverTarget, url: nil, fingerprint: fingerprint, trust: trust)
        session.askToProceed()
        let asked = try XCTUnwrap(session.dialogs.first, "Proceed is asked first")
        session.answer(asked.id, .ok)
        XCTAssertEqual(BrowserTrustExceptions.shared.allowed[serverTarget], [fingerprint])
        XCTAssertEqual(BrowserTrust.decide(target: serverTarget, fingerprint: fingerprint, exceptions: BrowserTrustExceptions.shared.allowed), .useTrust)

        // Nothing of either anywhere that outlives the run.
        let needles: [Data] = [clientTarget.host, serverTarget.host, fingerprint, fingerprint.uppercased()].map { Data($0.utf8) } + [der]
        for file in Self.files(under: AppEnvironment.supportDirectory) {
            guard let contents = try? Data(contentsOf: file, options: .mappedIfSafe) else { continue }
            for needle in needles { XCTAssertNil(contents.range(of: needle), "\(file.path) holds what was chosen") }
        }
        for defaults in [AppEnvironment.defaults, UserDefaults.standard] {
            let said = String(describing: defaults.dictionaryRepresentation())
            for word in [clientTarget.host, serverTarget.host, fingerprint, fingerprint.uppercased()] {
                XCTAssertFalse(said.contains(word), "the defaults hold \(word)")
            }
        }
        let stored = URLCredentialStorage.shared.allCredentials.keys.map(\.host)
        XCTAssertFalse(stored.contains(clientTarget.host) || stored.contains(serverTarget.host), "nothing in the credential store")

        // The keychain: neither the certificate nor its key was added,
        // and no password for either host. Asked by the item itself or its
        // host only — the user's keychain is never listed.
        let lookups: [[String: Any]] = [
            [kSecClass as String: kSecClassCertificate, kSecMatchItemList as String: [leaf]],
            [kSecClass as String: kSecClassKey, kSecMatchItemList as String: [key as Any]],
            [kSecClass as String: kSecClassInternetPassword, kSecAttrServer as String: clientTarget.host],
            [kSecClass as String: kSecClassInternetPassword, kSecAttrServer as String: serverTarget.host],
            [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: clientTarget.host],
            [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: serverTarget.host],
        ]
        for lookup in lookups {
            var query = lookup
            query[kSecReturnRef as String] = true
            query[kSecMatchLimit as String] = kSecMatchLimitOne
            var found: CFTypeRef?
            XCTAssertEqual(SecItemCopyMatching(query as CFDictionary, &found), errSecItemNotFound, "\(lookup[kSecClass as String] ?? "") in the keychain")
        }
    }

    private static func files(under root: URL) -> [URL] {
        guard let walk = FileManager.default.enumerator(at: root, includingPropertiesForKeys: [.isRegularFileKey]) else { return [] }
        var found: [URL] = []
        for case let url as URL in walk where (try? url.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile) == true {
            found.append(url)
        }
        return found
    }

    /// An isolated run offers only its stand-ins for a client certificate,
    /// never the keychain's; a server asking then asks the person, and the
    /// pick goes to WebKit for the session.
    func testAnIsolatedRunOffersOnlyItsStandInIdentities() throws {
        XCTAssertTrue(AppEnvironment.isIsolated)
        let identity = try XCTUnwrap(E2ERunner.selfSignedIdentity())
        let saved = BrowserClientIdentities.isolatedIdentities
        defer {
            BrowserClientIdentities.isolatedIdentities = saved
            BrowserClientIdentities.shared.forgetAll()
        }
        BrowserClientIdentities.isolatedIdentities = []
        XCTAssertTrue(BrowserClientIdentities.available(issuers: nil).isEmpty, "no keychain read in an isolated run")
        BrowserClientIdentities.isolatedIdentities = [identity]
        XCTAssertEqual(BrowserClientIdentities.available(issuers: nil).count, 1)

        let target = BrowserTrust.Target(host: "mtls-\(UUID().uuidString.prefix(8).lowercased()).localhost", port: 8443)
        let session = BrowserSession()
        defer { session.close() }
        let space = URLProtectionSpace(
            host: target.host, port: target.port, protocol: NSURLProtectionSpaceHTTPS, realm: nil,
            authenticationMethod: NSURLAuthenticationMethodClientCertificate)
        let challenge = URLAuthenticationChallenge(
            protectionSpace: space, proposedCredential: nil, previousFailureCount: 0, failureResponse: nil, error: nil, sender: NoSender())
        var given: (URLSession.AuthChallengeDisposition, URLCredential?)?
        session.webView(session.webView, didReceive: challenge) { disposition, credential in given = (disposition, credential) }
        XCTAssertNil(given, "asked first, not answered")
        let asked = try XCTUnwrap(session.dialogs.first)
        XCTAssertEqual(asked.dialog.kind, .identity(count: 1))
        session.answer(asked.id, .identity(0))
        XCTAssertEqual(given?.0, .useCredential)
        XCTAssertEqual(given?.1?.persistence, .forSession)
        XCTAssertNotNil(BrowserClientIdentities.shared.identity(for: target))
    }
}

/// A challenge's sender WebKit would be; the session answers through its
/// completion handler, never through this.
private final class NoSender: NSObject, URLAuthenticationChallengeSender {
    func use(_ credential: URLCredential, for challenge: URLAuthenticationChallenge) {}
    func continueWithoutCredential(for challenge: URLAuthenticationChallenge) {}
    func cancel(_ challenge: URLAuthenticationChallenge) {}
}
