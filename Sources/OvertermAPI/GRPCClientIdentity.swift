import Foundation
import NIOSSL

/// mTLS for gRPC: the client certificate bruno.json's `clientCertificates`
/// names for the request's host — a PEM certificate and key, or a PKCS#12
/// bundle — read from the files it names when the call connects, held in
/// memory for that connection only. Overterm writes none of it anywhere;
/// a passphrase is the collection's `{{variable}}`, an environment's
/// secret in the keychain (`APIVariables`), filled in like any other.
package enum GRPCClientIdentity {
    /// Where the identity comes from, its paths resolved against the
    /// collection and its passphrase filled in.
    package struct Source: Equatable, Sendable {
        /// bruno.json's `domain`, as it matched.
        package var domain: String
        package var certificate: URL?
        package var key: URL?
        package var bundle: URL?
        package var passphrase: String

        package init(domain: String, certificate: URL? = nil, key: URL? = nil, bundle: URL? = nil, passphrase: String = "") {
            self.domain = domain
            self.certificate = certificate
            self.key = key
            self.bundle = bundle
            self.passphrase = passphrase
        }

        /// What the request view says it presents: the files' names.
        package var summary: String {
            if let bundle { return bundle.lastPathComponent }
            return [certificate, key].compactMap { $0?.lastPathComponent }.joined(separator: " + ")
        }

        package static func == (a: Source, b: Source) -> Bool {
            a.domain == b.domain && a.certificate == b.certificate && a.key == b.key && a.bundle == b.bundle
        }
    }

    package struct Loaded: @unchecked Sendable {
        package var chain: [NIOSSLCertificate]
        package var key: NIOSSLPrivateKey
    }

    /// The largest certificate, key or bundle read: a real one is a few KB.
    package static let largest = 1 << 20

    /// The first of `certificates` for `host:port`, its paths and
    /// passphrase filled by `fill` (the request's variables) and resolved
    /// against `root`; nil when none is for it.
    package static func source(
        for host: String, port: Int, in certificates: [BrunoClientCertificate], root: URL?, fill: (String) -> String
    ) -> Source? {
        guard let entry = certificates.first(where: { $0.matches(host: host, port: port, domain: fill($0.domain)) }) else { return nil }
        func path(_ written: String) -> URL? {
            let text = (fill(written).trimmingCharacters(in: .whitespaces) as NSString).expandingTildeInPath
            guard !text.isEmpty else { return nil }
            if text.hasPrefix("/") || root == nil { return URL(fileURLWithPath: text).standardizedFileURL }
            return root!.appendingPathComponent(text).standardizedFileURL
        }
        let passphrase = fill(entry.passphrase)
        if entry.isPKCS12 { return Source(domain: entry.domain, bundle: path(entry.pfxFilePath), passphrase: passphrase) }
        return Source(domain: entry.domain, certificate: path(entry.certFilePath), key: path(entry.keyFilePath), passphrase: passphrase)
    }

    package struct Problem: LocalizedError, Equatable {
        package let message: String
        package var errorDescription: String? { message }
    }

    private static func read(_ url: URL?, _ what: String, _ source: Source) throws -> [UInt8] {
        guard let url else { throw Problem(message: "bruno.json's client certificate for \(source.domain) names no \(what) file.") }
        guard let data = FileManager.default.contents(atPath: url.path) else {
            throw Problem(message: "The client certificate's \(what) \(url.path) can't be read.")
        }
        guard data.count <= largest else { throw Problem(message: "The client certificate's \(what) \(url.lastPathComponent) is over 1 MB.") }
        return Array(data)
    }

    /// The certificate chain and key, read now.
    package static func load(_ source: Source) throws -> Loaded {
        // An unfilled {{name}} is no passphrase: said, not tried.
        if source.passphrase.contains("{{") {
            throw Problem(
                message: "The client certificate's passphrase \(source.passphrase) isn't defined — give it as a secret of the environment.")
        }
        let secret = Array(source.passphrase.utf8)
        if source.bundle != nil {
            let bytes = try read(source.bundle, "PKCS#12 bundle", source)
            do {
                let bundle = try NIOSSLPKCS12Bundle(buffer: bytes, passphrase: secret)
                guard !bundle.certificateChain.isEmpty else { throw Problem(message: "The PKCS#12 bundle holds no certificate.") }
                return Loaded(chain: bundle.certificateChain, key: bundle.privateKey)
            } catch let problem as Problem {
                throw problem
            } catch {
                throw Problem(
                    message: "The PKCS#12 bundle couldn't be opened — \(secret.isEmpty ? "it may need its passphrase" : "the passphrase may be wrong") (\(error)).")
            }
        }
        let chainBytes = try read(source.certificate, "certificate", source)
        let keyBytes = try read(source.key, "key", source)
        let chain: [NIOSSLCertificate]
        do {
            chain = try NIOSSLCertificate.fromPEMBytes(chainBytes)
        } catch {
            throw Problem(message: "The client certificate file has no PEM certificate (\(error)).")
        }
        guard !chain.isEmpty else { throw Problem(message: "The client certificate file has no PEM certificate.") }
        do {
            // Always with a callback: without one BoringSSL asks for an
            // encrypted key's passphrase on the app's stdin.
            let key = try NIOSSLPrivateKey(bytes: keyBytes, format: .pem) { give in give(secret) }
            return Loaded(chain: chain, key: key)
        } catch {
            throw Problem(
                message: "The client key couldn't be read — \(secret.isEmpty ? "if it is encrypted, give its passphrase" : "the passphrase may be wrong") (\(error)).")
        }
    }
}
