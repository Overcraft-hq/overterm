import CryptoKit
import Foundation

/// DER, as much of it as a certificate takes (X.690). Pure.
package enum DER {
    package static func element(_ tag: UInt8, _ content: [UInt8]) -> [UInt8] { [tag] + length(content.count) + content }

    package static func length(_ count: Int) -> [UInt8] {
        guard count >= 0x80 else { return [UInt8(count)] }
        var bytes: [UInt8] = []
        var rest = count
        while rest > 0 {
            bytes.insert(UInt8(rest & 0xFF), at: 0)
            rest >>= 8
        }
        return [0x80 | UInt8(bytes.count)] + bytes
    }

    package static func sequence(_ parts: [[UInt8]]) -> [UInt8] { element(0x30, parts.flatMap { $0 }) }
    package static func set(_ parts: [[UInt8]]) -> [UInt8] { element(0x31, parts.flatMap { $0 }) }
    package static func boolean(_ value: Bool) -> [UInt8] { [0x01, 0x01, value ? 0xFF : 0x00] }
    package static func octets(_ bytes: [UInt8]) -> [UInt8] { element(0x04, bytes) }
    package static func utf8(_ text: String) -> [UInt8] { element(0x0C, Array(text.utf8)) }
    /// A BIT STRING with no unused bits.
    package static func bits(_ bytes: [UInt8]) -> [UInt8] { element(0x03, [0] + bytes) }
    package static func explicit(_ number: UInt8, _ content: [UInt8]) -> [UInt8] { element(0xA0 | number, content) }

    /// A non-negative INTEGER from its big-endian bytes.
    package static func integer(_ bytes: [UInt8]) -> [UInt8] {
        var bytes = Array(bytes.drop { $0 == 0 })
        if bytes.isEmpty { bytes = [0] }
        if bytes[0] & 0x80 != 0 { bytes.insert(0, at: 0) }
        return element(0x02, bytes)
    }

    package static func integer(_ value: Int) -> [UInt8] {
        var bytes: [UInt8] = []
        var rest = value
        repeat {
            bytes.insert(UInt8(rest & 0xFF), at: 0)
            rest >>= 8
        } while rest > 0
        return integer(bytes)
    }

    package static func oid(_ dotted: String) -> [UInt8] {
        let arcs = dotted.split(separator: ".").compactMap { UInt64($0) }
        guard arcs.count >= 2 else { return element(0x06, []) }
        var body: [UInt8] = [UInt8(arcs[0] * 40 + arcs[1])]
        for arc in arcs.dropFirst(2) {
            var chunk: [UInt8] = [UInt8(arc & 0x7F)]
            var rest = arc >> 7
            while rest > 0 {
                chunk.insert(UInt8(rest & 0x7F) | 0x80, at: 0)
                rest >>= 7
            }
            body += chunk
        }
        return element(0x06, body)
    }

    /// UTCTime before 2050, GeneralizedTime from then (RFC 5280, 4.1.2.5).
    package static func time(_ date: Date) -> [UInt8] {
        let calendar = Calendar(identifier: .gregorian)
        let parts = calendar.dateComponents(in: TimeZone(identifier: "UTC")!, from: date)
        let year = parts.year ?? 2000
        let rest = String(
            format: "%02d%02d%02d%02d%02dZ", parts.month ?? 1, parts.day ?? 1, parts.hour ?? 0, parts.minute ?? 0, parts.second ?? 0)
        if year < 2050 { return element(0x17, Array((String(format: "%02d", year % 100) + rest).utf8)) }
        return element(0x18, Array((String(format: "%04d", year) + rest).utf8))
    }
}

/// Overterm's certificate authority for the containers' names
/// (`DockerDomains`) and the leaf certificates it signs, in memory: a P-256
/// key, certificates written in DER here, signed ECDSA-SHA256. The
/// authority is constrained to `localhost` (RFC 5280 name constraints): even
/// trusted, it vouches for no name outside `.localhost`. Its key is kept
/// only in the keychain (`DockerDomainKeyStore`); a leaf's key never leaves
/// memory.
package struct DockerDomainCA: Sendable {
    package let key: P256.Signing.PrivateKey
    package let certificate: Data

    /// The name Keychain Access shows.
    package static let commonName = "Overterm Local Development CA"

    package init(key: P256.Signing.PrivateKey, certificate: Data) {
        self.key = key
        self.certificate = certificate
    }

    /// A new authority, valid ten years from a day ago.
    package static func make(now: Date = Date()) throws -> DockerDomainCA {
        let key = P256.Signing.PrivateKey()
        let name = DockerDomainCertificate.name(commonName)
        let identifier = DockerDomainCertificate.keyIdentifier(key.publicKey)
        let extensions = [
            DockerDomainCertificate.extensionField("2.5.29.19", critical: true, DER.sequence([DER.boolean(true), DER.integer(0)])),
            // keyCertSign, cRLSign, digitalSignature.
            DockerDomainCertificate.extensionField("2.5.29.15", critical: true, DER.element(0x03, [0x01, 0x86])),
            DockerDomainCertificate.extensionField("2.5.29.14", critical: false, DER.octets(identifier)),
            // Permitted: dNSName localhost and every name under it.
            DockerDomainCertificate.extensionField(
                "2.5.29.30", critical: true,
                DER.sequence([DER.element(0xA0, DER.sequence([DER.element(0x82, Array(DockerDomainNames.suffix.utf8))]))])),
        ]
        let der = try DockerDomainCertificate.sign(
            issuer: name, subject: name, publicKey: key.publicKey, notBefore: now.addingTimeInterval(-86_400),
            notAfter: now.addingTimeInterval(3_650 * 86_400), extensions: extensions, by: key)
        return DockerDomainCA(key: key, certificate: Data(der))
    }

    /// A leaf for one name: its own key, valid 30 days from an hour ago
    /// (macOS takes no TLS certificate valid longer than 825 days), the name
    /// its only subjectAltName, for server authentication only.
    package func leaf(for host: String, now: Date = Date()) throws -> DockerDomainLeaf {
        let key = P256.Signing.PrivateKey()
        let extensions = [
            DockerDomainCertificate.extensionField("2.5.29.19", critical: true, DER.sequence([])),
            DockerDomainCertificate.extensionField("2.5.29.15", critical: true, DER.element(0x03, [0x07, 0x80])),
            DockerDomainCertificate.extensionField("2.5.29.37", critical: false, DER.sequence([DER.oid("1.3.6.1.5.5.7.3.1")])),
            DockerDomainCertificate.extensionField("2.5.29.17", critical: false, DER.sequence([DER.element(0x82, Array(host.utf8))])),
            DockerDomainCertificate.extensionField(
                "2.5.29.35", critical: false, DER.sequence([DER.element(0x80, DockerDomainCertificate.keyIdentifier(self.key.publicKey))])),
        ]
        let der = try DockerDomainCertificate.sign(
            issuer: DockerDomainCertificate.name(Self.commonName), subject: DockerDomainCertificate.name(host), publicKey: key.publicKey,
            notBefore: now.addingTimeInterval(-3_600), notAfter: now.addingTimeInterval(30 * 86_400), extensions: extensions, by: self.key)
        return DockerDomainLeaf(host: host, key: key, certificate: Data(der), made: now)
    }
}

/// A leaf certificate and its key, in memory only.
package struct DockerDomainLeaf: Sendable {
    package let host: String
    package let key: P256.Signing.PrivateKey
    package let certificate: Data
    package let made: Date

    /// Made again a week on: well inside its 30 days.
    package func isFresh(now: Date = Date()) -> Bool { now.timeIntervalSince(made) < 7 * 86_400 }
}

/// How a certificate is put together. Pure.
package enum DockerDomainCertificate {
    static let ecdsaWithSHA256 = DER.sequence([DER.oid("1.2.840.10045.4.3.2")])

    static func name(_ commonName: String) -> [UInt8] {
        DER.sequence([
            DER.set([DER.sequence([DER.oid("2.5.4.10"), DER.utf8("Overterm")])]),
            DER.set([DER.sequence([DER.oid("2.5.4.3"), DER.utf8(commonName)])]),
        ])
    }

    static func extensionField(_ oid: String, critical: Bool, _ value: [UInt8]) -> [UInt8] {
        DER.sequence([DER.oid(oid)] + (critical ? [DER.boolean(true)] : []) + [DER.octets(value)])
    }

    /// RFC 5280's method 1: SHA-1 of the public key's bits.
    static func keyIdentifier(_ key: P256.Signing.PublicKey) -> [UInt8] {
        Array(Insecure.SHA1.hash(data: key.x963Representation))
    }

    static func serial() -> [UInt8] {
        var bytes = (0..<16).map { _ in UInt8.random(in: 0...255) }
        bytes[0] = (bytes[0] & 0x7F) | 0x01
        return bytes
    }

    static func sign(
        issuer: [UInt8], subject: [UInt8], publicKey: P256.Signing.PublicKey, notBefore: Date, notAfter: Date, extensions: [[UInt8]],
        by signer: P256.Signing.PrivateKey
    ) throws -> [UInt8] {
        let tbs = DER.sequence([
            DER.explicit(0, DER.integer(2)),
            DER.integer(serial()),
            ecdsaWithSHA256,
            issuer,
            DER.sequence([DER.time(notBefore), DER.time(notAfter)]),
            subject,
            Array(publicKey.derRepresentation),
            DER.explicit(3, DER.sequence(extensions)),
        ])
        let signature = try signer.signature(for: Data(tbs))
        return DER.sequence([tbs, ecdsaWithSHA256, DER.bits(Array(signature.derRepresentation))])
    }

    /// PEM, for a certificate shown or saved.
    package static func pem(_ der: Data) -> String {
        let body = der.base64EncodedString(options: [.lineLength64Characters, .endLineWithLineFeed])
        return "-----BEGIN CERTIFICATE-----\n\(body)\n-----END CERTIFICATE-----\n"
    }
}
