use proptest::prelude::*;

use super::*;

/// Put together here, so that nobody who looks for tokens in a repository
/// takes one of these for real.
const GITHUB: &str = concat!("gh", "p_FakeGithubToken1234567890abcdefghij");
const SLACK: &str = concat!("xo", "xb-1234-5678-fakeSlackToken");
const JWT: &str = concat!("ey", "JhbGciOiJmYWtlIn0.eyJzdWIiOiJmYWtlIn0.ZmFrZS1zaWduYXR1cmU");
const BLOB: &str = "Ab3dEfGhIjKlMnOpQrStUvWxYz012345+/AbCdEfGhIjKlMn==";
const KEY: &str =
    concat!("-----BEGIN EC PRIV", "ATE KEY-----\nMHcFake\nFake\n-----END EC PRIV", "ATE KEY-----");

#[test]
fn a_credential_is_known_by_its_shape() {
    for (text, scrubbed) in [
        (format!("a {JWT} b"), "a •••••• b".to_owned()),
        (format!("\"{GITHUB}\""), "\"ghp_••••••\"".into()),
        (format!("{SLACK} and {SLACK}"), "xoxb-•••••• and xoxb-••••••".into()),
        ("Authorization: Bearer abc.def-fake".into(), "Authorization: Bearer ••••••".into()),
        ("authorization: Basic aHVudGVyMjI=".into(), "authorization: Basic ••••••".into()),
        (concat!("id AKIA", "IOSFODNN7EXAMPLE.").into(), "id ••••••.".into()),
        ("ya29.a0AfFakeFake x".into(), "ya29.•••••• x".into()),
        (format!("value {BLOB} in a line"), "value •••••• in a line".into()),
        (format!("value={BLOB}"), "value=••••••".into()),
        (format!("{BLOB}next, {BLOB}{BLOB}"), "••••••next, ••••••••••••".into()),
        (
            KEY.to_owned() + " x",
            concat!("-----BEGIN EC PRIV", "ATE KEY----- •••••• -----END EC PRIV", "ATE KEY----- x")
                .into(),
        ),
        (
            "back at http://localhost:8000/?code=hunter22&state=x".into(),
            "back at http://localhost:8000/?code=••••••&state=x".into(),
        ),
    ] {
        assert_eq!(scrub(&text), scrubbed, "{text}");
    }
}

#[test]
fn a_key_that_was_cut_is_masked_to_the_end() {
    let (cut, _) = KEY.split_once("-----END").unwrap();
    assert!(cut.contains("Fake") && !scrub(cut).contains("Fake"), "{}", scrub(cut));
}

#[test]
fn a_credential_is_known_by_the_name_before_it() {
    for (text, scrubbed) in [
        (r#"password: "correct horse battery""#, r#"password: "••••••""#),
        (r#"{"password":"p@ss w0rd","user":"jane"}"#, r#"{"password":"••••••","user":"jane"}"#),
        (
            r#"{"client_secret": "a \"quoted\" word", "n": 1}"#,
            r#"{"client_secret": "••••••", "n": 1}"#,
        ),
        ("passphrase='two words here' next", "passphrase='••••••' next"),
        ("DB_PASS=\"x y z\"", "DB_PASS=\"••••••\""),
        ("password=hunter22 rest", "password=•••••• rest"),
        ("password: 'it''s a secret' # db", "password: '••••••' # db"),
        ("password: \"correct horse", "password: \"••••••\""),
        ("password: \"correct horse\nnext: 1", "password: \"••••••\"\nnext: 1"),
        ("client-key-data: LS0tFake", "client-key-data: ••••••"),
        ("certificate-authority-data: LS0tFake", "certificate-authority-data: ••••••"),
        ("id-token: a refresh-token=b", "id-token: •••••• refresh-token=••••••"),
        ("idToken: a, accessToken: b", "idToken: ••••••, accessToken: ••••••"),
        ("aws_secret_access_key = a", "aws_secret_access_key = ••••••"),
        ("SecretAccessKey: a", "SecretAccessKey: ••••••"),
        (
            "export API_TOKEN: x db.pass=y&api_key=z",
            "export API_TOKEN: •••••• db.pass=••••••&api_key=••••••",
        ),
        ("token: \tabc-fake\nnext: 1", "token: \t••••••\nnext: 1"),
        // JSON that is quoted in a text: the value alone, what follows kept.
        (r#"bad: {\"token\":\"hunter22\"}"#, r#"bad: {\"token\":\"••••••\"}"#),
        (r#"{\"password\":\"p@ss w0"#, r#"{\"password\":\"••••••"#),
        (
            "https://b.example/o?X-Amz-Signature=0a1b2c&X-Amz-Security-Token=x%2Fy",
            "https://b.example/o?X-Amz-Signature=••••••&X-Amz-Security-Token=••••••",
        ),
    ] {
        assert_eq!(scrub(text), scrubbed, "{text}");
    }
}

#[test]
fn what_is_no_credential_stays_as_it_is() {
    let digest = format!("sha256:{}abcd", "3f2a9c".repeat(10));
    for text in [
        "",
        "bypass=true compass: north",
        "token:\n  value",
        "secret:\n  defaultMode: 420\n  secretName: web-tls",
        "secretName: web-tls, tokens: 3",
        &digest,
        "9c8fa27d1e3b4c5a6f7e8d9c0b1a2f3e4d5c6b7a",
        "4f1d7a2e-9c3b-4e8a-b1d6-7c2e9f0a3b5d",
        "acme-storefront-web-7d9f8c6b5d-x2x4z-and-more",
        "/var/lib/kubelet/pods/Abc123/volumes/kubernetes.io",
        "https://git.acme.example/Acme/Shop1/tree/main/overlays",
        "A_VERY_LONG_NAME_of_a_Setting_in_2026=on",
        "HorizontalPodAutoscalerWithoutDigits",
        "HorizontalPodAutoscaler/acme-web-frontend-v2",
        "TheQuickBrownFoxJumpsOverTheLazyDogAgainAndAgain",
    ] {
        let scrubbed = scrub(text);
        assert_eq!(scrubbed, text);
        assert!(matches!(scrubbed, Cow::Borrowed(_)), "{text}");
    }
}

#[test]
fn few_keys_look_like_words() {
    // A made-up row of numbers, the same each time (Knuth's).
    let mut number = 1_u64;
    let mut character = || {
        number =
            number.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"[(number >> 58) as usize]
    };
    let mut keys = (0..100_000).map(|_| (0..43).map(|_| character()).collect::<Vec<u8>>());
    let missed = keys.by_ref().filter(|key| !is_blob(key)).count();
    // Without one digit, most of them: such a run may be a name as well.
    assert!(missed < 120, "{missed}");
}

#[test]
fn an_excerpt_is_short_and_shows_nothing_twice_cut() {
    assert_eq!(excerpt("  a b \n", 3), "a b");
    assert_eq!(excerpt("abcd", 4), "abcd");
    assert_eq!(excerpt("abcde", 4), "abc…");
    assert_eq!(excerpt("ğüşiö", 4), "ğüş…");
    assert_eq!(excerpt("ğüşi", 4), "ğüşi");
    assert_eq!(excerpt("", 4), "");
    assert_eq!(excerpt("see https://jane:hunter22@h.example/x", 90), "see https://h.example/x");
    // What stands where the limit is, is masked before it is cut.
    let token = format!("{} password=hunter22", "a".repeat(20));
    assert_eq!(excerpt(&token, 32), format!("{} password=•…", "a".repeat(20)));
}

#[test]
fn a_text_without_end_is_read_to_a_bound_and_no_token_is_cut_there() {
    // All of it is one key, which takes no room, but for what is at the bound.
    let long = |last: &str| format!("password=\"{}\" {last}{last}", "x".repeat(64 * 1024 - 30));
    assert_eq!(excerpt(&long("hunter22hunter22"), 100), "password=\"••••••\"…");
    assert_eq!(excerpt(&"x".repeat(100_000), 100), "…");
}

proptest! {
    #[test]
    fn whatever_is_said_is_scrubbed_once(text in r#"(?s)([a-z =:"'\\/@.-]|token|password|://|Bearer |[A-Za-z0-9+/]{30,40}|\PC){0,40}"#) {
        let once = scrub(&text).into_owned();
        prop_assert_eq!(scrub(&once), &*once);
        prop_assert!(excerpt(&text, 20).chars().count() <= 20);
    }

    #[test]
    fn what_a_name_says_is_secret_is_never_left(
        before in r#"([ -~]{0,20}[ ,;{(])?"#,
        name in "(DB_|id-|x\\.)?(token|password|PASSWD|client_secret|apiKey|pwd)",
        between in r#"["']?[ \t]?[:=][ \t]?["']?"#,
        after in "[ ,;}&\"'][ -~]{0,20}",
    ) {
        let text = format!("{before}{name}{between}hunter22{after}");
        prop_assert!(!scrub(&text).contains("hunter22"), "{}", scrub(&text));
    }
}
