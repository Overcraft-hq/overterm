//! The binding against a real KDC (`realm`): a ticket got by kinit, a
//! context from initiator to acceptor, messages wrapped both ways; no
//! ticket said as such. Skipped, said, without MIT Kerberos's KDC tools.

#![cfg(any(target_os = "macos", target_os = "linux"))]

mod realm;

use overterm_gssapi::{Acceptor, Credential, Initiator};
use realm::{INNER, REALM, Realm};

#[test]
fn a_context_with_a_real_kdcs_ticket() {
    if std::env::var_os(INNER).is_some() {
        return inside();
    }
    let Some(realm) = Realm::start("ot", &["kafka/localhost"]) else { return };
    realm.kinit("ticket");
    realm.run_inner("a_context_with_a_real_kdcs_ticket", "ticket", "ticket");
    realm.run_inner("a_context_with_a_real_kdcs_ticket", "none", "none");
}

/// In the realm's environment: its config, cache and the service's keytab.
fn inside() {
    let mode = std::env::var("OVERTERM_KDC_MODE").unwrap_or_default();
    if mode == "none" {
        let refused = Credential::initiate(None).err().expect("no ticket in an empty cache");
        assert!(refused.no_credential(), "{refused:?}");
        return;
    }
    let mut initiator =
        Initiator::new("kafka@localhost", Credential::initiate(None).expect("the ticket")).unwrap();
    let mut acceptor = Acceptor::new().unwrap();
    let mut input: Option<Vec<u8>> = None;
    let mut rounds = 0;
    loop {
        rounds += 1;
        assert!(rounds < 5, "the context never settled");
        let step = initiator.step(input.as_deref()).expect("a token");
        if step.done && step.token.is_empty() {
            break;
        }
        let back = acceptor.step(&step.token).expect("accepted");
        if step.done {
            break;
        }
        input = Some(back.token);
    }
    assert_eq!(acceptor.peer(), Some(format!("ot@{REALM}").as_str()));
    let offer = acceptor.wrap(&[1, 0, 0x10, 0]).unwrap();
    assert_eq!(initiator.unwrap(&offer).unwrap(), [1, 0, 0x10, 0]);
    let reply = initiator.wrap(&[1, 0, 0, 0]).unwrap();
    assert_eq!(acceptor.unwrap(&reply).unwrap(), [1, 0, 0, 0]);
    // A tampered message is refused in GSS's words.
    let mut bent = offer.clone();
    let last = bent.len() - 1;
    bent[last] ^= 0xFF;
    let refused = initiator.unwrap(&bent).expect_err("tampered");
    assert!(!refused.said().is_empty());

    let nobody = Credential::initiate(Some(&format!("nobody@{REALM}")));
    assert!(nobody.is_err(), "no ticket for a principal the cache hasn't");
}
