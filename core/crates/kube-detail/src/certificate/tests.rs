use base64::engine::general_purpose::STANDARD;

use super::*;

/// The fake API server's TLS Secret's: self-signed, a CA.
const FAKE: &str = "-----BEGIN CERTIFICATE-----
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
";

/// 2026-11-04T03:59:47Z and 2036-11-01T03:59:47Z.
const START: i64 = 1_793_764_787;
const END: i64 = 2_109_124_787;

#[test]
fn a_tls_certificate_is_read() {
    let all = Certificate::all(FAKE);
    let [certificate] = &all[..] else { panic!("one: {all:?}") };
    assert_eq!(certificate.subject, "C=US, O=Acme Fake, CN=web.acme.example");
    assert_eq!(certificate.common_name.as_deref(), Some("web.acme.example"));
    assert!(certificate.is_self_signed() && certificate.is_ca);
    let names = [
        "DNS:web.acme.example",
        "DNS:*.shop.acme.example",
        "IP:10.0.0.12",
        "email:ops@acme.example",
    ];
    assert_eq!(certificate.names, names);
    assert_eq!((certificate.not_before, certificate.not_after), (START, END));
    assert_eq!(certificate.validity(START - 1), Validity::NotYet);
    assert_eq!(certificate.validity(START), Validity::Valid);
    assert_eq!(certificate.validity(END - 10 * DAY), Validity::Soon(10));
    assert_eq!(certificate.validity(END - 1), Validity::Soon(0));
    assert_eq!(certificate.validity(END), Validity::Expired);
}

#[test]
fn only_certificate_blocks_are_read() {
    let key = "-----BEGIN PRIVATE KEY-----\nbm90LWEta2V5\n-----END PRIVATE KEY-----\n";
    assert_eq!(Certificate::all(&format!("{key}{FAKE}{FAKE}")).len(), 2);
    assert_eq!(Certificate::all("fake-crt"), []);
    let empty = "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----";
    assert_eq!(Certificate::all(empty), []);
}

#[test]
fn a_certificate_cut_short_is_none() {
    let body: String = FAKE.lines().filter(|it| !it.starts_with("-----")).collect();
    let der = STANDARD.decode(body).unwrap();
    assert!(Certificate::read(&der).is_some());
    for length in (0..der.len()).step_by(7) {
        assert_eq!(Certificate::read(&der[..length]), None, "cut at {length}");
    }
    let mut corrupt = der.clone();
    corrupt[1] = 0xFF;
    assert_eq!(Certificate::read(&corrupt), None);
}

#[test]
fn base64_is_read_as_foundation_reads_it() {
    for (text, bytes) in [
        ("QUJD", Some(&b"ABC"[..])),
        ("QUJD====", Some(b"ABC")),
        ("QQ==QQ==", Some(b"A")),
        ("QUJ=D", Some(b"AB")),
        ("QR==", Some(b"A")),
        ("Q Q = =", Some(b"A")),
        ("QUJD\u{e9}", Some(b"ABC")),
        ("QQ", None),
        ("QQ=", None),
        ("QU=JD", None),
        ("=QUJD", None),
        ("====", None),
        ("AAAA=AAA", None),
        ("QUJDRA=", None),
    ] {
        assert_eq!(base64(text).as_deref(), bytes, "{text}");
    }
}

#[test]
fn a_bmp_string_is_read_as_foundation_reads_it() {
    let bmp = |bytes: &[u8]| string(&Node { tag: 0x1E, content: bytes });
    assert_eq!(bmp(&[0, 0x41, 0]).as_deref(), Some("A"));
    assert_eq!(bmp(&[0xD8, 0]), None);
}

proptest::proptest! {
    #[test]
    fn any_bytes_are_read_without_a_panic(bytes in proptest::collection::vec(proptest::num::u8::ANY, 0..400)) {
        let _ = Certificate::read(&bytes);
    }

    #[test]
    fn a_certificate_changed_anywhere_is_read_without_a_panic(at in 0usize..541, byte: u8) {
        let body: String = FAKE.lines().filter(|it| !it.starts_with("-----")).collect();
        let mut der = STANDARD.decode(body).unwrap();
        let at = at % der.len();
        der[at] = byte;
        let _ = Certificate::read(&der);
    }
}
