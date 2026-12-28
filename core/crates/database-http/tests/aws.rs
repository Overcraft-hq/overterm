//! AWS profiles under a scratch home of the test's own, and a stand-in AWS
//! CLI. Never the person's ~/.aws or their CLI.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;

use futures::executor::block_on;
use overterm_database_http::aws::{self, AwsCli, AwsProfiles};
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Processes, Runner};
use overterm_platform::{App, Platform};

const CREDENTIALS: &str = "[default]\naws_access_key_id = AKIDDEFAULT\naws_secret_access_key = s1\n\n# a comment\n[prod]\r\naws_access_key_id=AKIDPROD\r\naws_secret_access_key = s2\r\naws_session_token = t2\r\n";
const CONFIG: &str = "[default]\nregion = eu-west-1\n[profile prod]\nregion = us-west-2\n[profile sso]\nsso_start_url = https://x.awsapps.com/start\nregion = ap-south-1\n";

#[test]
fn profiles_are_read_from_the_home_given_and_the_cli_resolves_the_rest() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(home.path().join(".aws")).unwrap();
    std::fs::write(home.path().join(".aws/credentials"), CREDENTIALS).unwrap();
    std::fs::write(home.path().join(".aws/config"), CONFIG).unwrap();

    let offline = AwsProfiles::new(home.path(), None);
    let prod = offline.load("prod").unwrap();
    assert_eq!((prod.access_key.as_str(), prod.secret_key.as_str()), ("AKIDPROD", "s2"));
    assert_eq!(prod.session_token.as_deref().map(String::as_str), Some("t2"));
    assert_eq!(prod.region.as_deref(), Some("us-west-2"));
    assert_eq!(offline.load("").unwrap().region.as_deref(), Some("eu-west-1"), "no name: default");
    assert_eq!(offline.names(), ["default", "prod", "sso"]);
    assert_eq!(
        block_on(offline.resolve("sso")).unwrap_err().to_string(),
        "No access key for the AWS profile “sso” in ~/.aws/credentials — a test run doesn't ask the AWS CLI."
    );

    let platform = Platform::isolated(App::OVERTERM).unwrap();
    let processes = Processes::new(Guard::Nobody).unwrap();
    let bin = tempfile::tempdir().unwrap();
    let program = bin.path().join("aws");
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$*\" > '{}/asked'\ncase \"$*\" in *nobody*) echo 'The config profile (nobody) could not be found' >&2; exit 255;; esac\necho '{{\"Version\":1,\"AccessKeyId\":\"ASIASSO\",\"SecretAccessKey\":\"s3\",\"SessionToken\":\"t3\",\"Expiration\":\"2999-01-01T00:00:00Z\"}}'\n",
        bin.path().display()
    );
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
    let cli = AwsCli {
        runner: Runner::new(&processes, 1),
        environment: platform.environment(),
        program: Some(program),
    };
    let profiles = AwsProfiles::new(home.path(), Some(cli));
    let sso = block_on(profiles.resolve("sso")).unwrap();
    assert_eq!((sso.access_key.as_str(), sso.region.as_deref()), ("ASIASSO", Some("ap-south-1")));
    let asked = std::fs::read_to_string(bin.path().join("asked")).unwrap();
    assert_eq!(asked, "configure export-credentials --profile sso --format process\n");
    std::fs::remove_file(bin.path().join("asked")).unwrap();
    assert_eq!(profiles.load("sso").unwrap().access_key, "ASIASSO", "kept in memory");
    block_on(profiles.resolve("sso")).unwrap();
    assert!(!bin.path().join("asked").exists(), "not asked again while it holds");
    assert_eq!(
        block_on(profiles.resolve("prod")).unwrap().access_key,
        "AKIDPROD",
        "the file first"
    );

    let error = block_on(profiles.resolve("nobody")).unwrap_err().to_string();
    assert_eq!(
        error,
        "The AWS CLI couldn't give credentials for “nobody”: The config profile (nobody) could not be found An SSO profile signs in with aws sso login."
    );
}

#[test]
fn what_is_read_of_the_files_and_the_clis_answer() {
    let sections = aws::ini("[a]\nk = v = w\n; x\nloose = 1\n[ b ]\n");
    assert_eq!(sections["a"]["k"], "v = w");
    assert!(!sections.contains_key("b"), "a section with no keys, as Swift has it");
    assert!(aws::parse_export(r#"{"AccessKeyId":"","SecretAccessKey":"x"}"#, None).is_none());
    let (keys, expires) =
        aws::parse_export(r#"{"AccessKeyId":"A","SecretAccessKey":"S"}"#, Some("r".into()))
            .unwrap();
    assert_eq!((keys.access_key.as_str(), expires), ("A", None));
}
