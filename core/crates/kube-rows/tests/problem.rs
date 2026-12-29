//! Why there is no way to a cluster, and that nothing a program printed is said.

use overterm_kube_rows::problem::{Answer, Problem, SignIn, Why};
use overterm_kube_rows::wire::{Heard, Occasion};
use proptest::prelude::*;

const PLAIN: Option<&str> = Some("text/plain; charset=utf-8");

fn problem(body: &str, printed: &str, sign_in: &SignIn) -> Option<Problem> {
    let answer = Answer { code: 500, content_type: PLAIN, body: body.as_bytes(), printed };
    Problem::of_answer(answer, sign_in)
}

fn aws(profile: Option<&str>) -> SignIn {
    SignIn::Aws { profile: profile.map(Into::into) }
}

const AWS: &str = "getting credentials: exec: executable aws failed with exit code 255";
const OIDC: &str = "getting credentials: exec: executable kubectl failed with exit code 1";

#[test]
fn an_aws_session_that_is_over_is_signed_in_to_again() {
    let over = problem(AWS, "Token has expired", &aws(Some("dev"))).unwrap();
    assert_eq!(over, Problem::AwsSignIn { profile: Some("dev".into()) });
    assert!(over.stops(), "each try runs aws again");
    assert_eq!(over.command("acme").unwrap(), "aws sso login --profile dev");
    assert_eq!(
        over.said("acme"),
        "The AWS sign-in is over. Sign in again: aws sso login --profile dev"
    );
    let named = |profile: Option<&str>| {
        Problem::AwsSignIn { profile: profile.map(Into::into) }.command("acme").unwrap()
    };
    assert_eq!(named(None), "aws sso login");
    assert_eq!(named(Some("my profile")), "aws sso login --profile 'my profile'");
    assert_eq!(named(Some("a\u{15}b")), r"aws sso login --profile $'a\x15b'");
}

#[test]
fn no_sign_in_is_asked_for_where_it_wouldnt_help() {
    let endpoint = "Could not connect to the endpoint URL: \"https://sso.example/token\"";
    for (printed, why) in [
        (endpoint, Why::NotReached),
        ("The config profile (dev) could not be found", Why::NoProfile),
    ] {
        let found = problem(AWS, printed, &aws(Some("dev"))).unwrap();
        assert_eq!(found, Problem::NoCredentials(Some(why)), "{printed}");
        assert!(found.stops());
    }
}

#[test]
fn a_sign_in_in_a_browser_times_out_or_fails() {
    let late = "error: get-token: context deadline exceeded";
    assert_eq!(problem(OIDC, late, &SignIn::Browser), Some(Problem::SignInTimedOut));
    let failed = problem(OIDC, "error: invalid_grant", &SignIn::Browser).unwrap();
    assert_eq!(failed, Problem::SignInFailed(Some(Why::TakenBack)));
    assert_eq!(
        failed.said("acme dev"),
        "The sign-in failed: the sign-in is over, or was taken back. \
         To see all it says, run: kubectl --context 'acme dev' get ns"
    );
    // The last sign-in's word counts, not that of one hours ago.
    let both = format!("{late}\nerror: access_denied\nexit status 1\n");
    let last = problem(OIDC, &both, &SignIn::Browser);
    assert_eq!(last, Some(Problem::SignInFailed(Some(Why::Denied))));
    // Nothing known was printed: how it ended is what there is.
    let silent = problem(OIDC, "", &SignIn::Browser);
    assert_eq!(silent, Some(Problem::SignInFailed(Some(Why::Exit(1)))));
    let nothing = problem("getting credentials: strange", "", &SignIn::Browser).unwrap();
    assert_eq!(
        nothing.said("x"),
        "The sign-in failed. To see why, run: kubectl --context x get ns"
    );
}

#[test]
fn a_program_that_isnt_there_is_said_to_be_missing() {
    let gke = SignIn::Program("gke-gcloud-auth-plugin".into());
    for (body, sign_in, program) in [
        (
            "getting credentials: exec: executable gke-gcloud-auth-plugin not found\n\nIt looks like…",
            &gke,
            "gke-gcloud-auth-plugin",
        ),
        (
            r#"getting credentials: exec: executable aws not found: exec: "aws": executable file not found in $PATH"#,
            &aws(None),
            "aws",
        ),
        (
            "getting credentials: exec: fork/exec /opt/x/tool: no such file or directory",
            &SignIn::Program("tool".into()),
            "tool",
        ),
        (
            r#"getting credentials: exec: exec: "aws": executable file not found in %PATH%"#,
            &aws(None),
            "aws",
        ),
    ] {
        let found = problem(body, "", sign_in).unwrap();
        assert_eq!(found, Problem::NotInstalled { program: program.into(), hint: None });
        assert!(found.stops());
        assert_eq!(found.said("x"), format!("{program} isn't installed."));
    }
    // A program that is there may miss a file of its own.
    let printed = "open /home/jane/.kube/cache/x: no such file or directory";
    let there = problem(OIDC, printed, &SignIn::Browser);
    assert_eq!(there, Some(Problem::SignInFailed(Some(Why::Exit(1)))));

    let hinted = Problem::not_installed(&SignIn::Browser, Some("brew install kubelogin\n"));
    let said = "kubectl oidc-login isn't installed. brew install kubelogin";
    assert_eq!(hinted.said("x"), said);
    let none = Problem::NotInstalled { program: "aws".into(), hint: None };
    assert_eq!(Problem::not_installed(&aws(None), Some("  ")), none);
}

#[test]
fn a_cluster_that_isnt_reached_is_asked_again() {
    for body in [
        "dial tcp 10.0.0.10:6443: i/o timeout",
        "dial tcp: lookup k8s.acme.example: no such host",
        "Get \"https://k8s.acme.example/api\": connect: Connection Refused",
        "dial tcp 10.0.0.10:6443: connectex: No connection could be made because the target \
         machine actively refused it.",
    ] {
        let found = problem(body, "", &aws(None)).unwrap();
        assert_eq!(found, Problem::Unreachable, "{body}");
        assert!(!found.stops(), "the VPN comes back");
        assert_eq!(found.said("x"), "The cluster can't be reached (VPN?).");
        assert!(matches!(found.heard("why"), Heard::Broke("why")));
    }
    for (body, why) in [
        (
            "tls: failed to verify certificate: x509: certificate signed by unknown authority",
            Some(Why::CertificateOfNobody),
        ),
        (
            "x509: certificate has expired or is not yet valid: current time …",
            Some(Why::CertificateOutOfDate),
        ),
        (
            "x509: certificate is valid for a.example, not b.example",
            Some(Why::CertificateOfAnother),
        ),
        ("remote error: tls: internal error", Some(Why::NoTls)),
        ("http: server gave HTTP response to HTTPS client", Some(Why::NotTls)),
        ("net/http: TLS handshake timeout", Some(Why::TookTooLong)),
        ("Get \"https://k8s.acme.example/api\": EOF", Some(Why::Broke)),
        ("something else", None),
        ("", None),
    ] {
        let found = problem(body, "Token has expired", &aws(None)).unwrap();
        assert_eq!(found, Problem::Broken(why), "{body}");
        assert!(!found.stops());
    }
}

#[test]
fn what_the_server_says_itself_is_no_problem_of_the_ways() {
    let status = br#"{"kind":"Status","code":500,"message":"etcdserver: request timed out"}"#;
    let of = |code, content_type, body: &[u8], sign_in: &SignIn| {
        Problem::of_answer(Answer { code, content_type, body, printed: "" }, sign_in)
    };
    let itself = SignIn::Itself;
    assert_eq!(of(500, Some("Application/JSON"), b"getting credentials", &itself), None);
    assert_eq!(of(500, None, status, &itself), None);
    assert_eq!(of(403, PLAIN, b"Forbidden\n", &itself), None);
    assert_eq!(of(200, PLAIN, AWS.as_bytes(), &aws(None)), None);
    assert_eq!(of(503, PLAIN, b"dial tcp: connection refused", &itself), None);
    // Where a program signs in, each request after a 401 would run it again.
    let refused = of(401, Some("application/json"), b"{}", &aws(Some("dev"))).unwrap();
    assert_eq!(refused, Problem::Refused { program: "aws".into() });
    assert!(matches!(refused.heard("why"), Heard::Stopped("why")));
    assert!(of(401, None, b"", &SignIn::Browser).unwrap().stops());
    assert_eq!(of(401, None, b"{}", &itself), None, "nothing is run for it");
}

#[test]
fn how_a_context_signs_in_is_read_off_its_program() {
    for (command, arguments, is) in [
        ("aws", &["eks", "get-token", "--profile=ops"][..], aws(Some("ops"))),
        ("/opt/bin/aws", &["--profile", "dev", "--profile", "x"], aws(Some("dev"))),
        (r"C:\Program Files\Amazon\aws.exe", &["--profiles", "dev"], aws(None)),
        ("aws", &["--profile"], aws(None)),
        ("kubectl", &["oidc-login", "get-token"], SignIn::Browser),
        ("kubectl-oidc_login", &[], SignIn::Browser),
        ("kubectl", &["hello", "--x"], SignIn::Program("kubectl hello".into())),
        ("kubectl", &["--x"], SignIn::Program("kubectl".into())),
        ("gke-gcloud-auth-plugin", &[], SignIn::Program("gke-gcloud-auth-plugin".into())),
        ("", &[], SignIn::Program(String::new())),
    ] {
        assert_eq!(SignIn::of(command, arguments), is, "{command} {arguments:?}");
    }
    assert_eq!(SignIn::Itself.program(), None);
}

#[test]
fn a_proxy_that_didnt_start_says_why() {
    let printed = "I0101 x\nerror: context \"dev\" does not exist\n";
    let found = Problem::of_start(printed);
    assert_eq!(found, Problem::NotStarted(Some(Why::NoContext)));
    assert!(!found.stops());
    assert_eq!(
        found.said("dev"),
        "kubectl proxy didn't start: the kubeconfig has no such context. \
         To see all it says, run: kubectl --context dev proxy"
    );
    assert_eq!(Problem::of_start(""), Problem::NotStarted(None));
    // What it printed long ago is of something else.
    let long_ago = format!("{printed}{}", "Starting to serve\n".repeat(1_000));
    assert_eq!(Problem::of_start(&long_ago), Problem::NotStarted(None));
}

#[test]
fn a_sign_in_is_tried_again_only_when_a_person_asks_for_it() {
    let by_themselves = |problem: &Problem| match problem {
        Problem::AwsSignIn { .. }
        | Problem::SignInTimedOut
        | Problem::SignInFailed(_)
        | Problem::NotInstalled { .. }
        | Problem::NeedsTerminal
        | Problem::SigningIn
        | Problem::NoCredentials(_)
        | Problem::Refused { .. }
        | Problem::OpenToOthers { .. }
        | Problem::PathTooLong { .. } => false,
        // Whoever asks for nobody runs no program, so there is nothing to spare.
        Problem::NobodySignedIn
        | Problem::Unreachable
        | Problem::Broken(_)
        | Problem::NoKubectl
        | Problem::NoKubeconfig
        | Problem::NotStarted(_)
        | Problem::Closed
        | Problem::AllInUse { .. } => true,
    };
    let program = || "aws".to_owned();
    for problem in [
        Problem::AwsSignIn { profile: None },
        Problem::SignInTimedOut,
        Problem::SignInFailed(Some(Why::NotReached)),
        Problem::NotInstalled { program: program(), hint: None },
        Problem::NeedsTerminal,
        Problem::SigningIn,
        Problem::NoCredentials(None),
        Problem::Refused { program: program() },
        Problem::NobodySignedIn,
        Problem::Unreachable,
        Problem::Broken(None),
        Problem::NoKubectl,
        Problem::NoKubeconfig,
        Problem::NotStarted(None),
        Problem::OpenToOthers { folder: "/tmp".into() },
        Problem::PathTooLong { folder: "/tmp".into(), most: 103 },
        Problem::Closed,
        Problem::AllInUse { most: 4 },
    ] {
        assert!(problem.retries_on(Occasion::Press), "{problem:?}");
        for occasion in [Occasion::Front, Occasion::Network] {
            assert_eq!(problem.retries_on(occasion), by_themselves(&problem), "{problem:?}");
        }
        // Who follows a list keeps to the same.
        let is_stopped = matches!(problem.heard("x"), Heard::Stopped(_));
        assert_eq!(is_stopped, !by_themselves(&problem), "{problem:?}");
    }
}

/// Every problem there is, made of `text` wherever a program may have printed it.
fn all_of(text: &str) -> Vec<Problem> {
    let sign_ins = [
        SignIn::Itself,
        SignIn::Browser,
        aws(Some("dev")),
        SignIn::Program("gke-gcloud-auth-plugin".into()),
    ];
    let mut all = vec![Problem::of_start(text)];
    for sign_in in &sign_ins {
        for (body, printed) in [
            (text.to_owned(), text.to_owned()),
            (format!("getting credentials: {text}"), String::new()),
            (format!("getting credentials: exec: executable {text} not found"), text.to_owned()),
            (format!("exec: executable {text} failed with exit code 1"), format!("a\n{text}\nb")),
            (format!("exec plugin: invalid_grant {text}"), text.to_owned()),
            (format!("dial tcp: lookup {text}: no such host"), text.to_owned()),
            (format!("x509: {text}"), text.to_owned()),
        ] {
            all.extend(problem(&body, &printed, sign_in));
        }
        let refused =
            Answer { code: 401, content_type: None, body: text.as_bytes(), printed: text };
        all.extend(Problem::of_answer(refused, sign_in));
    }
    all
}

/// What a program may print, each with `secret` where its secret stands.
const PRINTED: &[&str] = &[
    "secret",
    "the answer was secret",
    r#"{"kind":"ExecCredential","status":{"token":"secret","clientKeyData":"secret"}}"#,
    "invalid_grant: refresh token secret has expired",
    "Authorization: Bearer secret",
    "https://jane:secret@login.acme.example/token?code=secret",
    "Unable to locate credentials for AKIA secret aws_secret_access_key=secret",
    "id_token=secret&refresh_token=secret",
    "-----BEGIN PRIVATE KEY-----\nsecret\n-----END PRIVATE KEY-----",
    "exit code secret",
    "error: context \"secret\" does not exist",
    "accessdenied secret timed out secret eof",
];

#[test]
fn nothing_a_program_printed_is_ever_said() {
    let jwt = concat!("ey", "JhbGciOiJmYWtlIn0.eyJzdWIiOiJmYWtlIn0.ZmFrZQ");
    for secret in ["hunter22", jwt, "p@ss w0rd", "123456789"] {
        for printed in PRINTED {
            let found = all_of(&printed.replace("secret", secret));
            assert!(found.len() > 24, "{printed}");
            for problem in found {
                let shown =
                    format!("{} {problem:?} {:?}", problem.said("acme"), problem.command("acme"));
                assert!(!shown.contains(secret), "{printed}: {shown}");
            }
        }
    }
    // A hint is the kubeconfig's, and said: what looks like a token is masked.
    let hint = format!("get one at https://jane:hunter22@acme.example with token={jwt}");
    let said = Problem::not_installed(&SignIn::Browser, Some(&hint)).said("x");
    assert!(!said.contains("hunter22") && !said.contains(jwt), "{said}");
}

proptest! {
    #[test]
    fn whatever_is_printed_nothing_of_it_is_said(
        before in r"\PC{0,30}",
        marked in "[a-z]{4}[0-9]{4}[A-Z]{4}",
        after in r"(?s).{0,30}",
        at in 0..PRINTED.len(),
    ) {
        for text in [format!("{before}{marked}{after}"), PRINTED[at].replace("secret", &marked)] {
            for problem in all_of(&text) {
                let shown = format!("{}{problem:?}", problem.said("x")).to_lowercase();
                prop_assert!(!shown.contains(&marked.to_lowercase()));
            }
        }
    }
}
