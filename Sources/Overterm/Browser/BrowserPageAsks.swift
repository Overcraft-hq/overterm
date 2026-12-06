import Foundation

/// What a page in the browser column asks of the person (BROW-G1): a
/// `prompt()`, a sign-in (HTTP Basic or Digest), a file to pick, where a
/// download goes, and whether to go on to a server on this Mac whose
/// certificate isn't trusted. `BrowserSession` asks with sheets — only on a
/// page that shows, never a parked one — and these are their words and
/// rules. Pure, but the session's list of servers passed this run.
package enum BrowserPageAsks {
    /// A server as the person reads it: its host, and its port unless the
    /// scheme's own.
    package static func site(host: String, port: Int) -> String {
        port <= 0 || port == 80 || port == 443 ? host : "\(host):\(port)"
    }

    /// A sign-in sheet's words. `secure`: the credential goes encrypted.
    /// `failed`: the last one given didn't work. Nothing is ever saved: the
    /// credential lasts until Overterm quits.
    package static func signIn(site: String, realm: String?, secure: Bool, failed: Bool) -> (title: String, detail: String) {
        var detail: [String] = []
        if failed { detail.append("That user name and password didn't work.") }
        if let realm, !realm.isEmpty { detail.append("It says: “\(realm)”.") }
        if !secure { detail.append("They are sent without encryption.") }
        detail.append("Kept until Overterm quits, never saved.")
        return ("Sign in to \(site)", detail.joined(separator: " "))
    }

    /// How many times a sign-in is asked again for one load before it gives up.
    package static let signInAttempts = 3

    /// A load that failed on the server's certificate: untrusted, expired,
    /// not yet valid, an unknown root. A connection that failed otherwise
    /// (TLS itself) isn't one.
    package static func isCertificateError(_ error: NSError) -> Bool {
        guard error.domain == NSURLErrorDomain else { return false }
        return [
            NSURLErrorServerCertificateHasBadDate, NSURLErrorServerCertificateUntrusted, NSURLErrorServerCertificateHasUnknownRoot,
            NSURLErrorServerCertificateNotYetValid,
        ].contains(error.code)
    }

    /// Whether an untrusted certificate may be passed this session: only a
    /// server on this Mac or its network (`BrowserLinks.isLocal`) — a dev
    /// server's self-signed certificate. A site elsewhere never is.
    package static func offersProceed(_ url: URL) -> Bool {
        url.scheme?.lowercased() == "https" && BrowserLinks.isLocal(url)
    }

    /// The question before passing one.
    package static func proceedQuestion(_ url: URL) -> (title: String, detail: String) {
        let site = site(host: url.host ?? "", port: url.port ?? 443)
        return (
            "\(site)'s certificate isn't trusted",
            "It is a server on this Mac or its network. Proceed loads it anyway until Overterm quits; a site elsewhere is never offered this."
        )
    }

    /// The servers passed this run, as `host:port`: memory only.
    @MainActor private static var passed: Set<String> = []

    @MainActor package static func passCertificate(of url: URL) {
        guard offersProceed(url), let host = url.host?.lowercased() else { return }
        passed.insert("\(host):\(url.port ?? 443)")
    }

    /// A server whose untrusted certificate the person passed this run.
    @MainActor package static func isPassed(host: String, port: Int) -> Bool {
        passed.contains("\(host.lowercased()):\(port <= 0 ? 443 : port)")
    }

    @MainActor package static func forgetPassed() { passed = [] }

    /// Whether a response is saved rather than shown: one WebKit can't
    /// show, or one its server sends as an attachment.
    package static func downloads(canShow: Bool, disposition: String?) -> Bool {
        if !canShow { return true }
        guard let disposition else { return false }
        return disposition.trimmingCharacters(in: .whitespaces).lowercased().hasPrefix("attachment")
    }

    /// A download's name as the save panel offers it: the server's name
    /// without a folder in it, never empty or hidden.
    package static func downloadName(_ suggested: String) -> String {
        let last = suggested.split(whereSeparator: { $0 == "/" || $0 == ":" || $0 == "\\" }).last.map(String.init) ?? ""
        let trimmed = last.trimmingCharacters(in: .whitespacesAndNewlines)
        let name = trimmed.drop(while: { $0 == "." })
        return name.isEmpty ? "download" : String(name)
    }
}
