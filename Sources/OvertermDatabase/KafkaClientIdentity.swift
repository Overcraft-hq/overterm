import Foundation
import NIOSSL

/// mTLS's client certificate: a PKCS#12 bundle, or a PEM certificate chain
/// and its private key. What signs — the bundle or the key — is kept in
/// the keychain with its passphrase (`DatabaseSecretKind.clientKey`,
/// `.clientPassphrase`), never in connections.json; only a PEM chain,
/// which is public, stays a file the connection names.
package enum KafkaClientIdentity {
    package struct Loaded {
        package var chain: [NIOSSLCertificate]
        package var key: NIOSSLPrivateKey
    }

    /// The largest key or bundle file read: a real one is a few KB.
    package static let largest = 1 << 20

    /// What the keychain keeps for a file picked: a PEM key as its text,
    /// a PKCS#12 bundle as base64.
    package static func stored(_ data: Data, format: DatabaseClientCertificate) throws -> String {
        guard data.count <= largest else { throw DatabaseError.failed("That file is over 1 MB — it isn't a key or a PKCS#12 bundle.") }
        switch format {
        case .none: return ""
        case .pkcs12: return data.base64EncodedString()
        case .pem:
            let text = String(decoding: data, as: UTF8.self)
            guard text.contains("-----BEGIN"), text.contains("PRIVATE KEY-----") else {
                throw DatabaseError.failed("That file has no PEM private key (-----BEGIN … PRIVATE KEY-----).")
            }
            return text
        }
    }

    /// The certificate and key to present, or nil when the connection
    /// names none. `stored` is the keychain's value, `chainPEM` the PEM
    /// chain's file's bytes.
    package static func load(
        _ format: DatabaseClientCertificate, stored: String?, passphrase: String?, chainPEM: [UInt8]?
    ) throws -> Loaded? {
        guard format != .none else { return nil }
        guard let stored, !stored.isEmpty else {
            throw DatabaseError.failed(
                format == .pkcs12
                    ? "The client certificate's PKCS#12 bundle isn't in the keychain — choose it again in Edit Connection…."
                    : "The client certificate's private key isn't in the keychain — choose it again in Edit Connection….")
        }
        let secret = Array((passphrase ?? "").utf8)
        switch format {
        case .none: return nil
        case .pkcs12:
            guard let bytes = Data(base64Encoded: stored) else { throw DatabaseError.failed("The keychain's PKCS#12 bundle is damaged — choose it again.") }
            do {
                let bundle = try NIOSSLPKCS12Bundle(buffer: Array(bytes), passphrase: secret)
                guard !bundle.certificateChain.isEmpty else { throw DatabaseError.failed("The PKCS#12 bundle holds no certificate.") }
                return Loaded(chain: bundle.certificateChain, key: bundle.privateKey)
            } catch let error as DatabaseError {
                throw error
            } catch {
                throw DatabaseError.failed(
                    "The PKCS#12 bundle couldn't be opened — \(secret.isEmpty ? "it may need its passphrase" : "the passphrase may be wrong") (\(error)).")
            }
        case .pem:
            guard let chainPEM, !chainPEM.isEmpty else {
                throw DatabaseError.failed("The client certificate file can't be read — choose it again in Edit Connection….")
            }
            let chain: [NIOSSLCertificate]
            do {
                chain = try NIOSSLCertificate.fromPEMBytes(chainPEM)
            } catch {
                throw DatabaseError.failed("The client certificate file has no PEM certificate (\(error)).")
            }
            guard !chain.isEmpty else { throw DatabaseError.failed("The client certificate file has no PEM certificate.") }
            let key: NIOSSLPrivateKey
            do {
                // Always with a callback: without one BoringSSL asks for an
                // encrypted key's passphrase on the app's stdin.
                key = try NIOSSLPrivateKey(bytes: Array(stored.utf8), format: .pem) { give in give(secret) }
            } catch {
                throw DatabaseError.failed(
                    "The private key couldn't be read — \(secret.isEmpty ? "if it is encrypted, give its passphrase" : "the passphrase may be wrong") (\(error)).")
            }
            return Loaded(chain: chain, key: key)
        }
    }
}
