//! The shared client-certificate loader over throwaway certificates made for
//! these tests (`tests/fixtures/mtls`, signed by "Overterm Test CA"): every
//! kind read, and each way one can't be.

use std::path::Path;

use overterm_database_tls::identity::{Unreadable, from_pem, from_pkcs12};
use overterm_database_tls::pki_types::CertificateDer;
use overterm_database_tls::pki_types::pem::PemObject;
use overterm_database_tls::{Trust, client_with};

fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mtls").join(name);
    std::fs::read(&path).unwrap_or_else(|it| panic!("{}: {it}", path.display()))
}

#[test]
fn every_kind_of_identity_is_read_and_can_be_presented() {
    let own = CertificateDer::from_pem_slice(&fixture("client.pem")).unwrap();
    for identity in [
        from_pem(&fixture("client.pem"), &fixture("client.key"), "").unwrap(),
        from_pem(&fixture("client.pem"), &fixture("client-encrypted.key"), "s3cret").unwrap(),
        from_pkcs12(&fixture("client.p12"), "s3cret").unwrap(),
        from_pkcs12(&fixture("client-legacy.p12"), "s3cret").unwrap(),
    ] {
        assert!(identity.chain.contains(&own));
        assert!(client_with(&Trust::System, Some(&identity)).is_ok());
    }
    // The bundle's key comes with its own certificate first.
    assert_eq!(from_pkcs12(&fixture("client.p12"), "s3cret").unwrap().chain[0], own);
}

#[test]
fn what_cant_be_read_says_which_part() {
    let chain = fixture("client.pem");
    let encrypted = fixture("client-encrypted.key");
    assert!(matches!(from_pem(&chain, &encrypted, "nope"), Err(Unreadable::Key(_))));
    assert!(matches!(from_pem(&chain, &encrypted, ""), Err(Unreadable::Key(_))));
    assert!(matches!(
        from_pem(&fixture("client.key"), &fixture("client.key"), ""),
        Err(Unreadable::NoCertificate(None))
    ));
    assert!(matches!(from_pkcs12(&fixture("client.p12"), "nope"), Err(Unreadable::Bundle(_))));
    assert!(matches!(from_pkcs12(b"not a bundle", ""), Err(Unreadable::Bundle(_))));

    let old = b"-----BEGIN EC PRIVATE KEY-----\nProc-Type: 4,ENCRYPTED\nDEK-Info: AES-256-CBC,00\n\nAAAA\n-----END EC PRIVATE KEY-----\n";
    let Err(Unreadable::Key(said)) = from_pem(&chain, old, "x") else {
        panic!("an old encrypted key is refused");
    };
    assert!(said.contains("openssl pkcs8 -topk8"), "{said}");
}
