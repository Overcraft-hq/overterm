import CryptoKit
import Foundation
import Security

/// A server certificate this Mac doesn't trust (browser plan, Stage 2): a
/// local development server's self-signed one, say. The page says so and
/// offers Show Certificate; a local address — and only a local address
/// whose name doesn't read as production — also offers Proceed, asked once
/// more on a sheet, for that host, port and certificate, until Overterm
/// quits. Never a global bypass, never on disk. Pure but for `fingerprint`.
package enum BrowserTrust {
    /// Where a certificate was refused: host and port.
    package struct Target: Hashable, Sendable {
        package var host: String
        package var port: Int

        package init(host: String, port: Int) {
            self.host = host.lowercased()
            self.port = port
        }

        /// As a sheet names it: the port unless 443.
        package var shown: String { port == 443 || port == 0 ? host : "\(host):\(port)" }
    }

    /// What the challenge is answered with.
    package enum Disposition: Equatable, Sendable {
        /// The system's own evaluation: trusted, or the load fails and the error page shows.
        case systemDefault
        /// Proceeded past for this run: the server's trust used as it is.
        case useTrust
    }

    /// Whether Proceed is offered for a refused certificate, and if not why.
    package enum Offer: Equatable, Sendable {
        case proceed
        case notLocal
        case production
    }

    /// The challenge's answer: the system's unless this run proceeded past
    /// this very certificate at this host and port.
    package static func decide(target: Target, fingerprint: String, exceptions: [Target: Set<String>]) -> Disposition {
        guard !fingerprint.isEmpty, let allowed = exceptions[target], allowed.contains(fingerprint) else { return .systemDefault }
        return .useTrust
    }

    /// Proceed only for a local address — the loopback, `*.localhost`,
    /// `*.test`, `*.local`, a private network's address — whose name
    /// doesn't read as production (`ProductionNames`): anything else is
    /// for Safari, where the person sees the whole story.
    package static func offer(for target: Target) -> Offer {
        guard isLocal(target.host) else { return .notLocal }
        return ProductionNames.matches(target.host) ? .production : .proceed
    }

    package static func isLocal(_ rawHost: String) -> Bool {
        let host = rawHost.lowercased().trimmingCharacters(in: CharacterSet(charactersIn: "[]."))
        if host == "localhost" || host == "::1" { return true }
        for suffix in [".localhost", ".test", ".local"] where host.hasSuffix(suffix) { return true }
        let parts = host.split(separator: ".").compactMap { Int($0) }
        guard parts.count == 4, host.split(separator: ".").count == 4, parts.allSatisfy({ (0...255).contains($0) }) else {
            // IPv6: unique local (fc00::/7) and link-local (fe80::/10).
            if host.contains(":") { return host.hasPrefix("fc") || host.hasPrefix("fd") || host.hasPrefix("fe8") || host.hasPrefix("fe9") || host.hasPrefix("fea") || host.hasPrefix("feb") }
            return false
        }
        switch (parts[0], parts[1]) {
        case (127, _), (10, _), (192, 168): return true
        case (172, 16...31): return true
        case (169, 254): return true
        default: return false
        }
    }

    /// The certificate errors of `NSURLErrorDomain` this page is for.
    package static func isCertificateError(_ error: NSError) -> Bool {
        error.domain == NSURLErrorDomain
            && [
                NSURLErrorSecureConnectionFailed, NSURLErrorServerCertificateHasBadDate, NSURLErrorServerCertificateUntrusted,
                NSURLErrorServerCertificateHasUnknownRoot, NSURLErrorServerCertificateNotYetValid,
            ].contains(error.code)
    }

    /// The leaf certificate's SHA-256, hex: what a proceed is tied to, so
    /// another certificate at the same address asks again.
    package static func fingerprint(_ trust: SecTrust) -> String {
        guard let chain = SecTrustCopyCertificateChain(trust) as? [SecCertificate], let leaf = chain.first else { return "" }
        let der = SecCertificateCopyData(leaf) as Data
        return SHA256.hash(data: der).map { String(format: "%02x", $0) }.joined()
    }

    /// The error page: what was refused and why, Show Certificate, and
    /// Proceed where it is offered. Its buttons post to the session with
    /// `nonce`, so no other page can press them; Proceed is asked once
    /// more on a sheet, which only the person answers.
    package static func errorPage(target: Target, reason: String, offer: Offer, nonce: String) -> String {
        func escaped(_ text: String) -> String {
            text.replacingOccurrences(of: "&", with: "&amp;").replacingOccurrences(of: "<", with: "&lt;").replacingOccurrences(of: ">", with: "&gt;")
                .replacingOccurrences(of: "\"", with: "&quot;")
        }
        let host = escaped(target.shown)
        let why: String =
            switch offer {
            case .proceed: ""
            case .notLocal:
                "<p class=note>Only a local address (localhost, 127.0.0.1, <code>*.localhost</code>, <code>*.test</code>, a private network's) can be proceeded to here. Open it in Safari to decide.</p>"
            case .production:
                "<p class=note>Its name reads as production, so Overterm doesn't offer to proceed. Open it in Safari to decide.</p>"
            }
        let proceed = offer == .proceed ? "<button id=proceed onclick=\"send('proceed')\">Proceed to \(host)…</button>" : ""
        return """
            <html><head><title>Certificate not trusted</title><style>
            body { font: 14px -apple-system; color: #bbb; background: #1e1f22; display: flex; align-items: center; justify-content: center; height: 90vh; }
            div { max-width: 520px; text-align: center } h2 { color: #ddd; font-weight: 600 } .note { font-size: 12px; color: #999 }
            button { font: 13px -apple-system; margin: 6px; padding: 5px 14px; border-radius: 6px; border: 1px solid #555; background: #2b2d31; color: #ddd }
            </style></head><body><div><div style="font-size: 32px">⚠︎</div>
            <h2>This Mac doesn't trust the certificate of \(host)</h2>
            <p>\(escaped(reason))</p>\(why)
            <p><button id=show onclick="send('show')">Show Certificate</button>\(proceed)</p>
            <script>function send(action) { window.webkit.messageHandlers.overtermTrust.postMessage({nonce: "\(nonce)", action}); }</script>
            </div></body></html>
            """
    }
}

/// The certificates this run proceeded past: by host and port, each tied
/// to one certificate's fingerprint. Memory only; gone at quit.
@MainActor
package final class BrowserTrustExceptions {
    package static let shared = BrowserTrustExceptions()
    package private(set) var allowed: [BrowserTrust.Target: Set<String>] = [:]

    package func allow(_ target: BrowserTrust.Target, fingerprint: String) {
        guard !fingerprint.isEmpty, BrowserTrust.offer(for: target) == .proceed else { return }
        allowed[target, default: []].insert(fingerprint)
    }

    package func forgetAll() { allowed = [:] }
}
