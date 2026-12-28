import Foundation
import XCTest

@testable import OvertermCore

/// A TLS Secret's certificate as Overterm reads it, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): `KubeCertificate.certificates`
/// over PEM texts — openssl's, and certificates put together here a field at
/// a time, odd ones among them — and how each stands at some times
/// (`validity`). Every name is made up; no signature is checked, so the
/// made ones are signed by nobody.
final class KubernetesCertificateAnswerTests: XCTestCase {
    private typealias Case = SharedAnswers.Case

    // MARK: Certificates as openssl writes them

    /// The fake API server's (`FakeKubeAPI.testCertificatePEM`): self-signed, a CA.
    private static let fake = """
        -----BEGIN CERTIFICATE-----
        MIICGTCCAb+gAwIBAgIUJhdJjT3JRkmt3Ptvm5KGC5ktqgYwCgYIKoZIzj0EAwIw
        PDELMAkGA1UEBhMCVVMxEjAQBgNVBAoMCUFjbWUgRmFrZTEZMBcGA1UEAwwQd2Vi
        LmFjbWUuZXhhbXBsZTAeFw0yNjExMDQwMzU5NDdaFw0zNjExMDEwMzU5NDdaMDwx
        CzAJBgNVBAYTAlVTMRIwEAYDVQQKDAlBY21lIEZha2UxGTAXBgNVBAMMEHdlYi5h
        Y21lLmV4YW1wbGUwWTATBgcqhkjOPQIBBggqhkjOPQMBBwNCAAS+sg4g9TeelMKQ
        5TsV7bm+CGcViCc8Zp4iHTnaaExp3A8XFUpRRiYjOTxunT1ROQihet1wPSTn4KaC
        VmNiJh04o4GeMIGbMB0GA1UdDgQWBBQIO2LTdUNYOLEhEeFhXYcw6j6pFzAfBgNV
        HSMEGDAWgBQIO2LTdUNYOLEhEeFhXYcw6j6pFzAPBgNVHRMBAf8EBTADAQH/MEgG
        A1UdEQRBMD+CEHdlYi5hY21lLmV4YW1wbGWCEyouc2hvcC5hY21lLmV4YW1wbGWH
        BAoAAAyBEG9wc0BhY21lLmV4YW1wbGUwCgYIKoZIzj0EAwIDSAAwRQIgTdkQUGPx
        IKDVcSsBMMBmV2BZA2VsweDm6YyBBnk14R8CIQCeYx7kKaXmavjhGtUWcP0uaS20
        rxE1/4N2qamc5VVWgg==
        -----END CERTIFICATE-----

        """

    /// A root, with a critical BasicConstraints.
    private static let root = """
        -----BEGIN CERTIFICATE-----
        MIIBwTCCAWegAwIBAgIBATAKBggqhkjOPQQDAjBQMQswCQYDVQQGEwJVUzESMBAG
        A1UECgwJQWNtZSBGYWtlMREwDwYDVQQLDAhQbGF0Zm9ybTEaMBgGA1UEAwwRQWNt
        ZSBGYWtlIFJvb3QgQ0EwHhcNMjYxMjI4MDkwODMyWhcNMzYxMjI1MDkwODMyWjBQ
        MQswCQYDVQQGEwJVUzESMBAGA1UECgwJQWNtZSBGYWtlMREwDwYDVQQLDAhQbGF0
        Zm9ybTEaMBgGA1UEAwwRQWNtZSBGYWtlIFJvb3QgQ0EwWTATBgcqhkjOPQIBBggq
        hkjOPQMBBwNCAASQYpTZ9ueusxje9BN1teMsqRY6FqeAKivNagB9WrYvZmhm6rUx
        wFxTz5vlno2mvZapwNuwfSc5+N+rqITaBUUVozIwMDAdBgNVHQ4EFgQU0VDE74Vw
        TbnWkOMvjfbREej1h2IwDwYDVR0TAQH/BAUwAwEB/zAKBggqhkjOPQQDAgNIADBF
        AiEAhAEuMqmeiC1dlf9NnSzGPn6fEv5nht2OTkcOxFEpR04CICWLvhNw25Hmv131
        V7DUjNFZqnFKPvsoJklFlMTHNNrR
        -----END CERTIFICATE-----

        """

    /// Signed by the root: every attribute the reader names, every kind of
    /// name it reads (an IPv6 address too), CA:FALSE, 90 days.
    private static let leaf = """
        -----BEGIN CERTIFICATE-----
        MIICcTCCAhigAwIBAgIBAjAKBggqhkjOPQQDAjBQMQswCQYDVQQGEwJVUzESMBAG
        A1UECgwJQWNtZSBGYWtlMREwDwYDVQQLDAhQbGF0Zm9ybTEaMBgGA1UEAwwRQWNt
        ZSBGYWtlIFJvb3QgQ0EwHhcNMjYxMjI4MDkwODMyWhcNMjcwMzI4MDkwODMyWjCB
        qjELMAkGA1UEBhMCVVMxEDAOBgNVBAgMB01hZGUgVXAxEDAOBgNVBAcMB05vd2hl
        cmUxEjAQBgNVBAoMCUFjbWUgRmFrZTENMAsGA1UECwwEU2hvcDEaMBgGA1UEAwwR
        c2hvcC5hY21lLmV4YW1wbGUxHzAdBgkqhkiG9w0BCQEWEG9wc0BhY21lLmV4YW1w
        bGUxFzAVBgoJkiaJk/IsZAEZFgdleGFtcGxlMFkwEwYHKoZIzj0CAQYIKoZIzj0D
        AQcDQgAEFTHtdYSBKxgAsSuqcbHZAqFw87JOVjvPRscTtZr8QP/BlyDNNb/+/C63
        M1FHvd59R8FDIOIaSNkia8MjlcVSQ6OBhzCBhDB3BgNVHREEcDBughFzaG9wLmFj
        bWUuZXhhbXBsZYITKi5zaG9wLmFjbWUuZXhhbXBsZYcECgAADIcQ/QAAAAAAAAAA
        AAAAAAAAEoYaaHR0cHM6Ly9zaG9wLmFjbWUuZXhhbXBsZS+BEG9wc0BhY21lLmV4
        YW1wbGUwCQYDVR0TBAIwADAKBggqhkjOPQQDAgNHADBEAiANq+4RGMNE6pzfPQjX
        ZL6RBCly35GWVGyfP/OdeSgtCAIgZ9zfWbQLr0nvUezdEWMobzhbOyJy/Uygkin5
        TM4kx3o=
        -----END CERTIFICATE-----

        """

    private static let key = "-----BEGIN PRIVATE KEY-----\nbm90LWEta2V5\n-----END PRIVATE KEY-----\n"

    // MARK: Certificates put together here

    private static func tlv(_ tag: UInt8, _ content: [UInt8]) -> [UInt8] {
        let count = content.count
        var length: [UInt8]
        if count < 0x80 {
            length = [UInt8(count)]
        } else {
            var bytes: [UInt8] = []
            var rest = count
            while rest > 0 {
                bytes.insert(UInt8(rest & 0xFF), at: 0)
                rest >>= 8
            }
            length = [0x80 | UInt8(bytes.count)] + bytes
        }
        return [tag] + length + content
    }

    private static func sequence(_ parts: [UInt8]...) -> [UInt8] { tlv(0x30, parts.flatMap { $0 }) }

    private static func oid(_ text: String) -> [UInt8] {
        let numbers = text.split(separator: ".").map { Int($0)! }
        var bytes: [UInt8] = [UInt8(numbers[0] * 40 + numbers[1])]
        for number in numbers.dropFirst(2) {
            var chunk: [UInt8] = [UInt8(number & 0x7F)]
            var rest = number >> 7
            while rest > 0 {
                chunk.insert(UInt8(rest & 0x7F) | 0x80, at: 0)
                rest >>= 7
            }
            bytes += chunk
        }
        return tlv(0x06, bytes)
    }

    /// A Name of single-valued RDNs: an OID, the string's tag, its bytes.
    private static func name(_ parts: [(String, UInt8, [UInt8])]) -> [UInt8] {
        tlv(0x30, parts.flatMap { tlv(0x31, sequence(oid($0.0), tlv($0.1, $0.2))) })
    }

    private static func utf8(_ text: String) -> [UInt8] { Array(text.utf8) }

    private static let acme = name([("2.5.4.6", 0x13, utf8("US")), ("2.5.4.10", 0x0C, utf8("Acme Fake")), ("2.5.4.3", 0x0C, utf8("made.acme.example"))])

    private static func utcTime(_ text: String) -> [UInt8] { tlv(0x17, utf8(text)) }
    private static func generalTime(_ text: String) -> [UInt8] { tlv(0x18, utf8(text)) }

    private static func extensionField(_ id: String, critical: Bool = false, _ value: [UInt8], valueTag: UInt8 = 0x04) -> [UInt8] {
        sequence(oid(id), critical ? tlv(0x01, [0xFF]) : [], tlv(valueTag, value))
    }

    private static func alternativeNames(_ names: [(UInt8, [UInt8])]) -> [UInt8] {
        extensionField("2.5.29.17", tlv(0x30, names.flatMap { tlv($0.0, $0.1) }))
    }

    private static func made(
        version: Bool = true, serialTag: UInt8 = 0x02, issuer: [UInt8] = acme, notBefore: [UInt8] = utcTime("260101000000Z"),
        notAfter: [UInt8] = utcTime("270101000000Z"), subject: [UInt8] = acme, uniqueIDs: Bool = false, extensions: [[UInt8]]? = nil, after: [UInt8] = []
    ) -> [UInt8] {
        var tbs: [UInt8] = version ? tlv(0xA0, tlv(0x02, [0x02])) : []
        tbs += tlv(serialTag, [0x01, 0x23])
        tbs += sequence(oid("1.2.840.10045.4.3.2"))
        tbs += issuer
        tbs += sequence(notBefore, notAfter)
        tbs += subject
        tbs += sequence(sequence(oid("1.2.840.10045.2.1"), oid("1.2.840.10045.3.1.7")), tlv(0x03, [0x00, 0x04, 0x01, 0x02]))
        if uniqueIDs { tbs += tlv(0x81, [0x00, 0xAB]) + tlv(0x82, [0x00, 0xCD]) }
        if let extensions { tbs += tlv(0xA3, tlv(0x30, extensions.flatMap { $0 })) }
        return sequence(tlv(0x30, tbs), sequence(oid("1.2.840.10045.4.3.2")), tlv(0x03, [0x00, 0x30, 0x00])) + after
    }

    private static func pem(_ der: [UInt8], width: Int = 64, lineEnd: String = "\n") -> String {
        let text = Data(der).base64EncodedString()
        var lines: [String] = []
        var rest = Substring(text)
        while !rest.isEmpty {
            lines.append(String(rest.prefix(width)))
            rest = rest.dropFirst(width)
        }
        return (["-----BEGIN CERTIFICATE-----"] + lines + ["-----END CERTIFICATE-----"]).joined(separator: lineEnd) + lineEnd
    }

    private static var madeOnes: [[UInt8]] {
        let basic = { (content: [UInt8], critical: Bool) in extensionField("2.5.29.19", critical: critical, content) }
        var all: [[UInt8]] = []
        all.append(made())
        all.append(made(version: false))
        all.append(made(issuer: name([("2.5.4.3", 0x0C, utf8("Acme Fake Issuing CA"))])))
        all.append(made(subject: tlv(0x30, [])))
        // The 1900s and the 2000s by UTCTime's two digits; GeneralizedTime's fractions; minutes only.
        all.append(made(notBefore: utcTime("491231235959Z"), notAfter: utcTime("500101000000Z")))
        all.append(made(notBefore: utcTime("9912312359Z"), notAfter: generalTime("20500101000000.123Z")))
        all.append(made(notBefore: generalTime("202601010000Z"), notAfter: generalTime("99991231235959Z")))
        // Times the reader refuses or rolls over.
        for (before, after) in [
            (utcTime("260101000000"), utcTime("270101000000Z")), (utcTime("2601010000Z0"), utcTime("270101000000Z")), (utcTime("26010100000Z"), utcTime("270101000000Z")),
            (utcTime("26a101000000Z"), utcTime("270101000000Z")), (generalTime("2026010100000Z"), utcTime("270101000000Z")), (tlv(0x04, utf8("260101000000Z")), utcTime("270101000000Z")),
            (utcTime("261301000000Z"), utcTime("270100000000Z")), (utcTime("260230246060Z"), utcTime("270101000000Z")), (utcTime("Z"), utcTime("270101000000Z")),
            (generalTime("20260101000000.Z"), generalTime("2026010100.5Z")), (utcTime("٢٦0101000000Z"), utcTime("270101000000Z")),
        ] {
            all.append(made(notBefore: before, notAfter: after))
        }
        // Names of every string kind, an attribute unnamed, a second CN, a string of no kind.
        all.append(
            made(
                subject: name([
                    ("2.5.4.3", 0x14, [0x4D, 0xFC, 0x6C, 0x6C, 0x65, 0x72]), ("2.5.4.3", 0x0C, utf8("second.acme.example")), ("2.5.4.11", 0x1E, [0x00, 0x53, 0x00, 0x68, 0x00, 0x6F, 0x00, 0x70]),
                    ("2.5.4.7", 0x16, utf8("Nowhere")), ("2.5.4.8", 0x12, utf8("12")), ("2.5.4.5", 0x1A, utf8("ABC123")), ("2.5.4.42", 0x0C, utf8("Ada")),
                    ("1.2.840.113549.1.9.1", 0x16, utf8("ops@acme.example")), ("0.9.2342.19200300.100.1.25", 0x16, utf8("example")), ("2.5.4.10", 0x04, utf8("Acme")),
                    ("2.5.4.10", 0x0C, [0xFF, 0xFE, 0x41]), ("2.5.4.10", 0x1E, [0x00, 0x41, 0x00]), ("2.5.4.10", 0x0C, utf8("Ünïcödé 名前")),
                ])))
        all.append(made(subject: tlv(0x30, tlv(0x31, sequence(oid("2.5.4.3"), tlv(0x0C, utf8("a")), tlv(0x0C, utf8("b")))))))
        all.append(made(subject: tlv(0x30, tlv(0x31, sequence(oid("2.5.4.3"), tlv(0x0C, utf8("one"))) + sequence(oid("2.5.4.10"), tlv(0x0C, utf8("two")))))))
        all.append(made(subject: tlv(0x30, tlv(0x30, sequence(oid("2.5.4.3"), tlv(0x0C, utf8("in a sequence")))))))
        all.append(made(subject: name([("1.3.6.1.4.1.311.60.2.1.3", 0x13, utf8("US")), ("2.5.4.65", 0x0C, utf8("pseudonym"))])))
        // An arc too long for a number, one never ended, a first byte past 2.39, none at all.
        for id: [UInt8] in [[0x55, 0x04] + Array(repeating: 0xFF, count: 12) + [0x01], [0x55, 0x04, 0x83], [0xFF, 0x01], []] {
            all.append(made(subject: tlv(0x30, tlv(0x31, sequence(tlv(0x06, id), tlv(0x0C, utf8("odd")))))))
        }
        // Extensions: alternative names of every kind, odd addresses, what is passed over.
        all.append(
            made(extensions: [
                alternativeNames([
                    (0x82, utf8("made.acme.example")), (0x81, utf8("ops@acme.example")), (0x86, utf8("spiffe://acme.example/shop")), (0x87, [192, 168, 0, 1]),
                    (0x87, [0x20, 0x01, 0x0D, 0xB8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x01]), (0x87, [1, 2, 3, 4, 5]), (0x87, []), (0xA0, sequence(oid("1.3.6.1.4.1.311.20.2.3"))),
                    (0xA4, acme), (0x88, oid("1.2.3")), (0x82, [0xFF, 0x41]),
                ])
            ]))
        all.append(made(extensions: [basic(sequence(tlv(0x01, [0xFF]), tlv(0x02, [0x00])), true)]))
        all.append(made(extensions: [basic(sequence(tlv(0x01, [0x00])), false)]))
        all.append(made(extensions: [basic(sequence(), false)]))
        all.append(made(extensions: [basic(sequence(tlv(0x02, [0x01])), false)]))
        all.append(made(extensions: [basic(tlv(0x31, tlv(0x01, [0x01])), false)]))
        all.append(made(extensions: [basic(sequence(tlv(0x01, [])), false)]))
        all.append(made(extensions: [basic([], false)]))
        all.append(made(extensions: [alternativeNames([(0x82, utf8("one.acme.example"))]), alternativeNames([(0x82, utf8("two.acme.example"))])]))
        all.append(made(extensions: [extensionField("2.5.29.17", tlv(0x30, tlv(0x82, utf8("not.read.example"))), valueTag: 0x03)]))
        all.append(made(extensions: [extensionField("2.5.29.17", tlv(0x31, tlv(0x82, utf8("a set.example"))))]))
        all.append(made(extensions: [extensionField("2.5.29.17", [0x30, 0x05, 0x82])]))
        all.append(made(extensions: [extensionField("2.5.29.15", critical: true, tlv(0x03, [0x07, 0x80])), alternativeNames([(0x82, utf8("after.acme.example"))])]))
        all.append(made(extensions: [tlv(0x30, oid("2.5.29.17")), alternativeNames([(0x82, utf8("kept.acme.example"))])]))
        all.append(made(extensions: [[0x30, 0x03, 0x06]]))
        all.append(made(uniqueIDs: true, extensions: [alternativeNames([(0x82, utf8("ids.acme.example"))]), basic(sequence(tlv(0x01, [0xFF])), true)]))
        all.append(made(extensions: [basic(sequence(tlv(0x01, [0xFF])), true)], after: [0x05, 0x00]))
        // What isn't a certificate's shape.
        all.append(made(serialTag: 0x04))
        all.append(made(issuer: tlv(0x31, [])))
        all.append(made(notBefore: utcTime("260101000000Z") + utcTime("270101000000Z")))
        all.append([0x30, 0x00])
        all.append([0x31, 0x03, 0x30, 0x01, 0x00])
        all.append([0x1F, 0x01, 0x00])
        all.append([0x30, 0x85, 0x01, 0x00, 0x00, 0x00, 0x00])
        all.append([0x30, 0x80, 0x00, 0x00])
        all.append([0x30, 0x84, 0xFF, 0xFF, 0xFF, 0xFF])
        all.append([])
        return all
    }

    // MARK: The cases

    private static func seconds(_ date: Date) -> Int { Int(date.timeIntervalSince1970.rounded(.down)) }

    private static func said(_ validity: KubeCertificate.Validity) -> Any {
        switch validity {
        case .valid: "valid"
        case .expiringSoon(let days): ["expiring-soon": days]
        case .expired: "expired"
        case .notYetValid: "not-yet-valid"
        }
    }

    /// The times each is asked about: around its start and its end, and 30 days before it.
    private static func times(_ certificates: [KubeCertificate]) -> [Int] {
        var times: Set<Int> = [0, 1_798_761_600]
        for certificate in certificates {
            let (start, end) = (seconds(certificate.notBefore), seconds(certificate.notAfter))
            times.formUnion([start - 1, start, start + 86_400, end - 30 * 86_400 - 1, end - 30 * 86_400, end - 86_399, end - 1, end, end + 1])
        }
        return times.sorted()
    }

    private static func answer(_ pem: String, at times: [Int]) -> Any {
        KubeCertificate.certificates(inPEM: pem).map { certificate -> [String: Any] in
            [
                "subject": certificate.subject, "common-name": certificate.commonName ?? NSNull(), "issuer": certificate.issuer,
                "alternative-names": certificate.alternativeNames, "not-before": seconds(certificate.notBefore), "not-after": seconds(certificate.notAfter),
                "ca": certificate.isCA, "self-signed": certificate.isSelfSigned,
                "validity": times.map { said(certificate.validity(at: Date(timeIntervalSince1970: TimeInterval($0)))) },
            ]
        }
    }

    private static var texts: [String] {
        var texts = [fake, root, leaf, leaf + root, key + leaf + key + root, fake + fake]
        texts += [fake.replacingOccurrences(of: "\n", with: "\r\n"), fake.replacingOccurrences(of: "\n", with: ""), "  junk before\n" + fake + "junk after"]
        texts += madeOnes.map { pem($0) }
        texts += [pem(made(), width: 76, lineEnd: "\r\n"), pem(made(), width: 1_000)]
        // Base64 that is cut, padded oddly, or holds what isn't base64.
        let body = Data(made()).base64EncodedString()
        for odd in [
            body + "=", String(body.dropLast()), String(body.dropLast(2)), body.replacingOccurrences(of: "=", with: ""), " \t" + body + " ", body + "*", "AAAA",
            "AAA", "AA==", "A===", "AAAA=AAA", "====", "", "!!!!", "QQ", "QQ=", "QQ==", "QUI", "QUI=", "QUJD", "Q Q = =", "QQ==QQ==",
        ] {
            texts.append("-----BEGIN CERTIFICATE-----\n\(odd)\n-----END CERTIFICATE-----\n")
        }
        // Blocks that never close, close first, or come inside each other.
        texts += [
            "fake-crt", "", "-----BEGIN CERTIFICATE-----\n" + body, "-----END CERTIFICATE-----\n-----BEGIN CERTIFICATE-----\n\(body)\n",
            "-----BEGIN CERTIFICATE-----\n-----BEGIN CERTIFICATE-----\n\(body)\n-----END CERTIFICATE-----\n",
            "-----BEGIN CERTIFICATE-----\(body)-----END CERTIFICATE----------BEGIN CERTIFICATE-----\(body)-----END CERTIFICATE-----",
            "-----BEGIN TRUSTED CERTIFICATE-----\n\(body)\n-----END TRUSTED CERTIFICATE-----\n", "-----begin certificate-----\n\(body)\n-----end certificate-----\n",
            "-----BEGIN CERTIFICATE-----\n\(body)\n-----END CERTIFICATE-----\n".replacingOccurrences(of: "\n", with: "\u{2028}"),
        ]
        // A certificate cut short, and one with a byte changed.
        let der = [UInt8](Data(base64Encoded: fake.split(separator: "\n").filter { !$0.hasPrefix("-----") }.joined())!)
        for length in stride(from: 0, to: der.count, by: 41) { texts.append(pem(Array(der.prefix(length)))) }
        for (at, byte) in [(1, UInt8(0xFF)), (2, 0x00), (4, 0x31), (6, 0x01), (7, 0xA1)] {
            var corrupt = der
            corrupt[at] = byte
            texts.append(pem(corrupt))
        }
        var seen: Set<[UInt8]> = []
        return texts.filter { seen.insert(Array($0.utf8)).inserted }
    }

    func testCertificatesAreReadAsOvertermReadsThem() {
        var cases: [Case] = []
        for text in Self.texts {
            let times = Self.times(KubeCertificate.certificates(inPEM: text))
            cases.append(Case(["pem": text, "at": times], Self.answer(text, at: times)))
        }
        SharedAnswers.check("kubernetes", "certificate", cases)
    }
}
