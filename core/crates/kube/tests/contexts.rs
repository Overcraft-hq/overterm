//! Which kubeconfigs are read, by whom, and which contexts they make.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use overterm_kube::settings::{self, Class, ContextSettings, Metrics, SavedChart};
use overterm_kube::{Auth, Contexts, Heading, Kubeconfigs, Reading, Why};
use overterm_kube_rows::problem::SignIn;
use overterm_platform::process::Environment;
use overterm_platform::{App, Folder, Platform};
use overterm_settings::read;
use overterm_settings::value::Value;

/// A run of the test's own, with a home and nothing in it.
struct Run {
    platform: Platform,
    home: PathBuf,
}

/// Contexts as `aws eks update-kubeconfig`, kubelogin and kubeadm write them.
const EVERY_WAY: &str = "\
apiVersion: v1
kind: Config
current-context: arn:aws:eks:eu-west-1:111122223333:cluster/acme-live
preferences: {}
clusters:
- cluster:
    certificate-authority-data: Q0FDRVJU
    server: https://ABC.gr7.eu-west-1.eks.example
  name: arn:aws:eks:eu-west-1:111122223333:cluster/acme-live
- cluster: {server: 'https://admin:hunter22@shop.example/k8s'}
  name: shop
contexts:
- context:
    cluster: arn:aws:eks:eu-west-1:111122223333:cluster/acme-live
    user: arn:aws:eks:eu-west-1:111122223333:cluster/acme-live
  name: arn:aws:eks:eu-west-1:111122223333:cluster/acme-live
- context: {cluster: shop, namespace: payments, user: oidc}
  name: shop
- context:
    cluster: gone
    user: gone
  name: gone
users:
- name: arn:aws:eks:eu-west-1:111122223333:cluster/acme-live
  user:
    exec:
      apiVersion: client.authentication.k8s.io/v1beta1
      args:
      - --region
      - eu-west-1
      - eks
      - get-token
      - --cluster-name
      - acme-live
      - --profile
      - acme
      command: aws
      env:
      - name: AWS_SECRET_ACCESS_KEY
        value: hunter22
      interactiveMode: IfAvailable
- name: oidc
  user:
    exec:
      args: [oidc-login, get-token, --oidc-client-secret=hunter22]
      command: kubectl
      installHint: |
        brew install kubelogin
      interactiveMode: Always
";

impl Run {
    fn new() -> Self {
        let platform = Platform::isolated(App::OVERTERM).unwrap();
        let home = platform.folders().make(Folder::Home).unwrap();
        Self { platform, home }
    }

    /// Writes a file that was left alone long since.
    fn write(&self, path: &str, text: &str) -> PathBuf {
        self.write_at(path, text, now() - Duration::from_secs(3600))
    }

    fn write_at(&self, path: &str, text: &str, modified: SystemTime) -> PathBuf {
        let path = self.home.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        fs::File::options().write(true).open(&path).unwrap().set_modified(modified).unwrap();
        path
    }

    fn files(&self, list: &[&Path], more: &[&str]) -> Kubeconfigs {
        let mut environment = self.platform.environment().without("KUBECONFIG");
        if !list.is_empty() {
            environment = environment.with("KUBECONFIG", std::env::join_paths(list).unwrap());
        }
        let more: Vec<_> = more.iter().map(|&path| path.to_owned()).collect();
        Kubeconfigs::of(&self.platform, &environment, &more)
    }

    fn read(&self, text: &str) -> Contexts {
        let file = self.write("read", text);
        let reading = read_now(&mut self.files(&[&file], &[]));
        assert_eq!(reading.unread, []);
        reading.contexts
    }
}

/// A whole second, which every file system can keep.
fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_790_000_000)
}

fn read_now(files: &mut Kubeconfigs) -> Reading {
    files.read(&BTreeMap::new(), now())
}

fn names(contexts: &Contexts) -> Vec<&str> {
    contexts.iter().map(|context| &*context.name).collect()
}

fn one(name: &str) -> String {
    format!("contexts: [{{name: {name}, context: {{cluster: c, user: u}}}}]\n")
}

fn set(text: &str) -> BTreeMap<String, ContextSettings> {
    let value = read::value(text).unwrap().unwrap();
    settings::of_contexts(Value::from_json(&value).as_ref())
}

fn marked(name: &str) -> Contexts {
    let run = Run::new();
    run.read(&one(name))
}

// What a kubeconfig says.

#[test]
fn contexts_are_read_as_the_programs_write_them() {
    let contexts = Run::new().read(EVERY_WAY);
    let live = contexts.current().unwrap();
    assert_eq!(live.name, "arn:aws:eks:eu-west-1:111122223333:cluster/acme-live");
    assert_eq!(live.server.as_deref(), Some("https://ABC.gr7.eu-west-1.eks.example"));
    assert_eq!(live.namespace, None);
    let Some(Auth::Program(aws)) = &live.auth else { panic!("{:?}", live.auth) };
    assert_eq!(aws.sign_in, SignIn::Aws { profile: Some("acme".into()) });
    assert_eq!(aws.needs, Path::new("aws"));
    assert!(!aws.needs_terminal);

    let shop = contexts.get("shop").unwrap();
    assert_eq!(shop.namespace.as_deref(), Some("payments"));
    assert_eq!(shop.server.as_deref(), Some("https://shop.example/k8s"), "without its password");
    let Some(Auth::Program(oidc)) = &shop.auth else { panic!("{:?}", shop.auth) };
    assert_eq!(oidc.sign_in, SignIn::Browser);
    assert_eq!(oidc.needs, Path::new("kubectl-oidc_login"));
    assert_eq!(oidc.hint.as_deref(), Some("brew install kubelogin\n"));
    assert!(oidc.needs_terminal);

    let gone = contexts.get("gone").unwrap();
    assert_eq!((&gone.server, &gone.auth), (&None, &None), "in no file");
}

#[test]
fn each_way_to_sign_in_is_known_by_its_kind_alone() {
    let ways = [
        ("token: ghp_fake", Auth::Token),
        ("tokenFile: /run/token", Auth::Token),
        ("{client-certificate-data: Q0VSVA==, client-key-data: S0VZ}", Auth::Certificate),
        ("{username: admin, password: \"hunter22\"}", Auth::Password),
        (
            "auth-provider: {name: gcp, config: {access-token: ghp_fake}}",
            Auth::Provider("gcp".into()),
        ),
        ("{}", Auth::Nothing),
        ("null", Auth::Nothing),
        ("token: null", Auth::Nothing),
        ("token: ''", Auth::Nothing),
        ("token: '~'", Auth::Token),
        // Of several, the one that may want something of a person.
        ("{token: ghp_fake, client-certificate: a, username: b}", Auth::Token),
        ("{token: ghp_fake, auth-provider: {name: gcp}}", Auth::Provider("gcp".into())),
    ];
    for (way, auth) in ways {
        let text = format!(
            "contexts: [{{name: a, context: {{cluster: c, user: u}}}}]\nusers:\n- name: u\n  user:\n    {way}\n"
        );
        assert_eq!(Run::new().read(&text).get("a").unwrap().auth, Some(auth), "{way}");
    }
}

#[test]
fn no_credential_is_in_anything_that_is_kept() {
    let text = format!(
        "{EVERY_WAY}\
- name: bearer
  user:
    token: \"hunter22\"
- name: basic # hunter22
  user:
    username: admin
    password: |
      hunter22
- name: older
  user:
    auth-provider:
      name: oidc
      config:
        client-secret: hunter22
        idp-issuer-url: https://issuer.example
"
    );
    let run = Run::new();
    let file = run.write("read", &text);
    let mut files = run.files(&[&file], &[]);
    let reading = read_now(&mut files);
    let everything = format!("{reading:?} {reading:#?} {files:?}");
    assert!(everything.contains("shop.example"));
    for gone in ["hunter22", "issuer.example", "--region", "AWS_SECRET", "admin"] {
        assert!(!everything.contains(gone), "{gone}");
    }
}

#[test]
fn a_program_named_by_a_path_is_looked_for_where_kubectl_does() {
    let run = Run::new();
    let of = |command: &str, args: &str| {
        let text = format!(
            "contexts: [{{name: a, context: {{user: u}}}}]\n\
             users: [{{name: u, user: {{exec: {{command: {command}, args: {args}}}}}}}]\n"
        );
        let contexts = run.read(&text);
        let Some(Auth::Program(program)) = &contexts.get("a").unwrap().auth else { panic!() };
        program.needs.clone()
    };
    assert_eq!(of("gke-gcloud-auth-plugin", "[]"), Path::new("gke-gcloud-auth-plugin"));
    // Beside the kubeconfig, not beside the app.
    assert_eq!(of("./bin/sign-in", "[]"), run.home.join("./bin/sign-in"));
    let full = run.home.join("sign-in");
    assert_eq!(of(&format!("'{}'", full.display()), "[]"), full);
    // kubectl is there; its plugin may not be.
    assert_eq!(of("kubectl", "[oidc-login, get-token]"), Path::new("kubectl-oidc_login"));
    assert_eq!(of("kubectl", "[--v=9]"), Path::new("kubectl"));
    assert_eq!(of("kubectl", "[]"), Path::new("kubectl"));
}

#[test]
fn a_program_goes_before_all_other_ways_to_sign_in() {
    let contexts = Run::new().read(
        "contexts: [{name: a, context: {user: u, namespace: 'null'}}]\n\
         users: [{name: u, user: {token: ghp_fake, auth-provider: {name: gcp}, exec: {command: aws}}}]\n",
    );
    let a = contexts.get("a").unwrap();
    assert!(matches!(a.auth, Some(Auth::Program(_))));
    assert_eq!(a.namespace.as_deref(), Some("null"), "a name in quotes is a name");
    assert_eq!(Auth::Token.sign_in(), SignIn::Itself);
    assert_eq!(a.auth.as_ref().unwrap().sign_in(), SignIn::Aws { profile: None });
}

#[test]
fn json_utf_16_and_an_empty_file_are_read() {
    let json = r#"{"kind": "Config", "current-context": "a",
        "contexts": [{"name": "a", "context": {"cluster": "c", "user": "u", "namespace": "shop"}}],
        "users": [{"name": "u", "user": {"token": "ghp_fake"}}]}"#;
    let contexts = Run::new().read(json);
    let a = contexts.current().unwrap();
    assert_eq!((a.namespace.as_deref(), &a.auth), (Some("shop"), &Some(Auth::Token)));

    let run = Run::new();
    for (mark, bytes_of) in
        [([0xFF, 0xFE], u16::to_le_bytes as fn(u16) -> [u8; 2]), ([0xFE, 0xFF], u16::to_be_bytes)]
    {
        let units = json.encode_utf16().flat_map(bytes_of);
        let bytes: Vec<_> = mark.into_iter().chain(units).collect();
        let file = run.write("utf-16", "");
        fs::write(&file, bytes).unwrap();
        assert_eq!(names(&read_now(&mut run.files(&[&file], &[])).contexts), ["a"]);
    }
    assert!(Run::new().read("").is_empty());
    assert!(Run::new().read("# nothing yet\n").is_empty());
    assert_eq!(names(&Run::new().read(&format!("\u{FEFF}{}", one("a")))), ["a"]);
}

#[test]
fn what_comes_after_the_document_has_to_be_yaml_too() {
    let run = Run::new();
    for (after, line) in [(" }", 1), ("\n}", 2), ("\n\n\n  ]", 4), ("\na: b", 2), ("\n@", 2)] {
        let file = run.write("two", &format!("{{{}}}{after}\n", one("a").trim_end()));
        let reading = read_now(&mut run.files(&[&file], &[]));
        assert!(reading.contexts.is_empty(), "{after}");
        assert_eq!(reading.unread[0].why, Why::Broken { line }, "{after}");
    }
}

#[test]
fn a_file_that_nests_or_repeats_without_end_is_only_not_read() {
    let run = Run::new();
    for text in
        ["[".repeat(200_000), "? ".repeat(200_000), "- ".repeat(200_000), "{a: ".repeat(200_000)]
    {
        let file = run.write("deep", &text);
        let reading = read_now(&mut run.files(&[&file], &[]));
        assert!(reading.contexts.is_empty());
        assert_eq!(reading.unread.len(), 1);
    }
}

// Which files.

#[test]
fn the_first_file_that_names_something_counts() {
    let run = Run::new();
    let first = run.write(
        "first",
        "clusters: [{name: both, cluster: {server: 'https://first'}}]\n\
         contexts: [{name: both, context: {cluster: both, user: both, namespace: one}}]\n\
         users: [{name: both, user: {token: ghp_fake}}]\n",
    );
    let second = run.write(
        "second",
        "current-context: second\n\
         clusters: [{name: both, cluster: {server: 'https://second'}}, {name: other, cluster: {server: 'https://other'}}]\n\
         contexts: [{name: both, context: {cluster: both, user: both, namespace: two}}, {name: second, context: {cluster: other, user: both}}]\n\
         users: [{name: both, user: {client-certificate-data: Q0VSVA==}}]\n",
    );
    let third = run.write("third", "current-context: both\n");
    let contexts = read_now(&mut run.files(&[&first, &second, &third], &[])).contexts;
    assert_eq!(names(&contexts), ["both", "second"]);
    let both = contexts.get("both").unwrap();
    assert_eq!(
        (both.namespace.as_deref(), both.server.as_deref()),
        (Some("one"), Some("https://first"))
    );
    assert_eq!(both.file, first);
    let second = contexts.current().unwrap();
    assert_eq!((&*second.name, second.server.as_deref()), ("second", Some("https://other")));
    assert_eq!(second.auth, Some(Auth::Token), "a user of the first file, wherever it is used");
    assert_eq!(
        second.files().collect::<Vec<_>>(),
        [&*run.home.join("first"), &*second.file, &*third]
    );
}

#[test]
fn the_files_are_those_kubectl_reads_and_a_persons_own() {
    let run = Run::new();
    run.write(".kube/config", &one("usual"));
    let a = run.write("a", &one("a"));
    let b = run.write("more/b.yaml", &one("b"));
    run.write("more/a.yaml", &one("a2"));
    run.write("more/.hidden", &one("hidden"));
    run.write("more/below/c", &one("below"));
    run.write("d", &one("d"));
    run.write("e", &one("e"));
    let read = |list: &[&Path], more: &[&str]| {
        let reading = read_now(&mut run.files(list, more));
        assert_eq!(reading.unread, []);
        names(&reading.contexts).join(" ")
    };
    assert_eq!(read(&[], &[]), "usual");
    assert_eq!(read(&[&a], &[]), "a");
    // An empty entry, one that isn't there, one that isn't a full path, twice.
    // `Cargo.toml` is there, in the folder a test stands in.
    let gone = run.home.join("gone");
    assert_eq!(read(&[&b, Path::new(""), &gone, Path::new("Cargo.toml"), &b, &a], &[]), "b a");
    assert_eq!(read(&[Path::new(""), Path::new("")], &[]), "", "named, and nothing in it");
    let more = ["~/more", "~/.kube/config", "$HOME/d", "${HOME}/e", "~/a", "Cargo.toml", " "];
    assert_eq!(read(&[&a], &more), "a a2 b usual d e");

    let mut unset = run.platform.environment().with("KUBECONFIG", "");
    let of = |environment: &Environment| {
        let mut files = Kubeconfigs::of(&run.platform, environment, &[]);
        names(&files.read(&BTreeMap::new(), now()).contexts).join(" ")
    };
    assert_eq!(of(&unset), "usual", "set to nothing is not set");
    // Its home is where `HOME` says, and only there.
    let other = run.home.join("other");
    unset.set("HOME", &other);
    if cfg!(windows) {
        unset.set("USERPROFILE", &other);
    }
    assert_eq!(of(&unset), "");
    run.write("other/.kube/config", &one("elsewhere"));
    assert_eq!(of(&unset), "elsewhere");
    assert_eq!(of(&Environment::empty()), "usual");
}

#[test]
fn what_isnt_a_kubeconfig_is_said_in_our_words_and_kept_from_kubectl() {
    let run = Run::new();
    let good = run.write("good", &one("good"));
    let broken = run.write("broken", "contexts:\n- [ghp_fake\nusers: }\n");
    let another = run.write("another", "kind: Deployment\nspec: {}\n");
    let list = run.write("list", "- a\n- b\n");
    let nothing = run.write("nothing", "resources: [a.yaml]\n");
    let folder = run.home.join("folder");
    fs::create_dir(&folder).unwrap();
    let reading =
        read_now(&mut run.files(&[&broken, &another, &list, &nothing, &folder, &good], &[]));
    assert_eq!(names(&reading.contexts), ["good"]);
    // One file it can't read, and `kubectl` reads none.
    assert_eq!(reading.contexts.get("good").unwrap().files().collect::<Vec<_>>(), [&*good]);
    let whys: Vec<_> = reading.unread.iter().map(|unread| (&unread.file, &unread.why)).collect();
    assert_eq!(whys.len(), 4);
    assert!(matches!(whys[0], (file, Why::Broken { line: 2..=4 }) if *file == broken), "{whys:?}");
    assert_eq!(whys[1..3], [(&another, &Why::Another), (&list, &Why::Another)]);
    assert_eq!(whys[3], (&folder, &Why::NoFile));
    for unread in &reading.unread {
        let said = unread.to_string();
        assert!(said.contains(&unread.file.display().to_string()), "{said}");
        assert!(!said.contains("ghp_fake"), "{said}");
    }
}

#[test]
fn too_much_is_not_read() {
    let run = Run::new();
    let long = run.write("long", "");
    fs::File::options().write(true).open(&long).unwrap().set_len((16 << 20) + 1).unwrap();
    assert_eq!(read_now(&mut run.files(&[&long], &[])).unread[0].why, Why::TooLong);

    for at in 0..502 {
        run.write(&format!("many/{at:03}"), &one(&format!("n{at}")));
    }
    let reading = read_now(&mut run.files(&[&run.home.join("many/501")], &["~/many"]));
    assert_eq!(reading.contexts.iter().count(), 500);
    let first = overterm_kube::Unread { file: run.home.join("many/499"), why: Why::TooMany };
    assert_eq!(reading.unread, [first], "only the first that isn't read is named");
}

#[cfg(unix)]
#[test]
fn a_pipe_is_not_waited_for() {
    let run = Run::new();
    let pipe = run.home.join("pipe");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status().unwrap();
    assert!(made.success());
    assert_eq!(read_now(&mut run.files(&[&pipe], &[])).unread[0].why, Why::NoFile);
}

// The person's own files.

#[test]
fn no_run_of_a_test_reads_a_file_that_isnt_its_own() {
    let run = Run::new();
    // Another run's home stands for the person's.
    let persons = Run::new();
    let file = persons.write(".kube/config", &one("theirs"));
    let folder = persons.home.join(".kube");
    let own = run.write("own", &one("own"));

    // Whatever names it: the variable, a setting, a home, a folder.
    let more = [file.to_str().unwrap(), folder.to_str().unwrap()];
    let reading = read_now(&mut run.files(&[&file, &own], &more));
    assert_eq!(names(&reading.contexts), ["own"]);
    assert_eq!(reading.contexts.get("own").unwrap().files().collect::<Vec<_>>(), [&*own]);
    let whys: Vec<_> = reading.unread.iter().map(|unread| (&unread.file, &unread.why)).collect();
    assert_eq!(whys, [(&file, &Why::NotThisRuns), (&folder, &Why::NotThisRuns)], "and lists none");

    let mut environment = Environment::empty().with("HOME", &persons.home);
    if cfg!(windows) {
        environment.set("USERPROFILE", &persons.home);
    }
    let mut files = Kubeconfigs::of(&run.platform, &environment, &[]);
    let reading = files.read(&BTreeMap::new(), now());
    assert!(reading.contexts.is_empty());
    assert_eq!(reading.unread[0].why, Why::NotThisRuns);

    // A way out of the folder and back in is seen through.
    let around = run.home.join("..").join(run.home.file_name().unwrap()).join("own");
    assert_eq!(names(&read_now(&mut run.files(&[&around], &[])).contexts), ["own"]);
}

#[cfg(unix)]
#[test]
fn a_link_to_the_persons_file_is_followed_and_refused() {
    let (run, persons) = (Run::new(), Run::new());
    persons.write(".kube/config", &one("theirs"));
    std::os::unix::fs::symlink(persons.home.join(".kube"), run.home.join(".kube")).unwrap();
    let reading = read_now(&mut run.files(&[], &["~/.kube"]));
    assert!(reading.contexts.is_empty());
    assert!(reading.unread.iter().all(|unread| unread.why == Why::NotThisRuns));
    assert_eq!(reading.unread.len(), 2);

    // Within the run's own home a link is as good as the file.
    let own = run.write("own", &one("own"));
    std::os::unix::fs::symlink(own, run.home.join("link")).unwrap();
    let reading = read_now(&mut run.files(&[&run.home.join("link")], &[]));
    assert_eq!(names(&reading.contexts), ["own"]);
}

/// The person's own platform can't be had here at all, which is what the rest
/// rests on.
#[test]
fn a_test_has_no_platform_but_its_own() {
    assert!(Platform::the_persons(App::OVERTERM).is_err());
}

// A file that is being written.

#[test]
fn half_a_file_isnt_taken_for_the_whole() {
    let run = Run::new();
    let file = run.write("config", &format!("current-context: a\n{}", one("a")));
    let mut files = run.files(&[&file], &[]);
    let set = BTreeMap::new();
    let later = |millis| now() + Duration::from_millis(millis);
    let reading = files.read(&set, now());
    assert_eq!((names(&reading.contexts), reading.again), (vec!["a"], None));

    // Emptied first, as `kubectl` does it.
    run.write_at("config", "", later(0));
    let reading = files.read(&set, later(100));
    assert_eq!(names(&reading.contexts), ["a"], "what it said before");
    assert_eq!(reading.contexts.get("a").unwrap().files().count(), 1);
    assert_eq!(reading.again, Some(Duration::from_millis(900)));

    // Then half of it, which is YAML too.
    run.write_at("config", "current-context: b\n", later(1000));
    let reading = files.read(&set, later(1100));
    assert_eq!(
        (names(&reading.contexts), reading.again),
        (vec!["a"], Some(Duration::from_millis(900)))
    );

    run.write_at("config", &one("b"), later(2000));
    assert_eq!(names(&files.read(&set, later(2100)).contexts), ["a"]);
    let reading = files.read(&set, later(3000));
    assert_eq!(
        (names(&reading.contexts), reading.again),
        (vec!["b"], None),
        "left alone for a second"
    );
    assert_eq!(files.read(&set, later(9000)).again, None);
}

#[test]
fn a_file_is_missed_only_once_it_stays_away() {
    let run = Run::new();
    let file = run.write("config", &one("a"));
    let mut files = run.files(&[&file], &[]);
    let set = BTreeMap::new();
    let later = |millis| now() + Duration::from_millis(millis);
    files.read(&set, now());
    assert_eq!(run.files(&[&run.home.join("gone")], &[]).read(&set, now()).again, None);
    fs::remove_file(&file).unwrap();
    let reading = files.read(&set, later(100));
    assert_eq!(
        (names(&reading.contexts), reading.again),
        (vec!["a"], Some(Duration::from_secs(1)))
    );
    let reading = files.read(&set, later(1100));
    assert_eq!((reading.contexts.is_empty(), reading.again), (true, None));
    // And there again: what it says counts at once, there is nothing else.
    run.write_at("config", &one("b"), later(1200));
    let reading = files.read(&set, later(1300));
    assert_eq!(
        (names(&reading.contexts), reading.again),
        (vec!["b"], Some(Duration::from_millis(900)))
    );
}

#[test]
fn a_file_that_breaks_and_stays_broken_is_said() {
    let run = Run::new();
    let file = run.write("config", &one("a"));
    let mut files = run.files(&[&file], &[]);
    let set = BTreeMap::new();
    files.read(&set, now());
    run.write_at("config", "contexts: [", now());
    let reading = files.read(&set, now());
    assert_eq!((names(&reading.contexts), reading.unread.len()), (vec!["a"], 0));
    let reading = files.read(&set, now() + Duration::from_secs(1));
    assert_eq!((reading.contexts.is_empty(), reading.unread.len()), (true, 1));
    // Put right, it counts at once: there is nothing good to keep.
    run.write_at("config", &one("b"), now() + Duration::from_secs(2));
    let reading = files.read(&set, now() + Duration::from_secs(2));
    assert_eq!((names(&reading.contexts), reading.unread.len()), (vec!["b"], 0));
}

#[test]
fn a_clock_that_is_wrong_keeps_nothing_waiting() {
    let run = Run::new();
    let file = run.write_at("config", &one("a"), now() + Duration::from_secs(86_400));
    let mut files = run.files(&[&file], &[]);
    let set = BTreeMap::new();
    let reading = files.read(&set, now());
    assert_eq!(
        (names(&reading.contexts), reading.again),
        (vec!["a"], Some(Duration::from_secs(1)))
    );
    // Nothing new, and still to be looked at again.
    let reading = files.read(&set, now() + Duration::from_millis(300));
    assert_eq!(reading.again, Some(Duration::from_millis(700)));
    assert_eq!(files.read(&set, now() + Duration::from_secs(1)).again, None);
    // Set back by a day meanwhile.
    let back = now() - Duration::from_secs(86_400);
    assert_eq!(files.read(&set, back).again, Some(Duration::from_secs(1)));
    let reading = files.read(&set, back + Duration::from_secs(1));
    assert_eq!((names(&reading.contexts), reading.again), (vec!["a"], None));
}

// What a person set.

#[test]
fn nothing_but_a_person_makes_a_context_production() {
    for name in
        ["prod", "acme-production", "live", "eu-prd-1", "arn:aws:eks:eu-west-1:1:cluster/prod"]
    {
        let contexts = marked(&format!("'{name}'"));
        let context = contexts.get(name).unwrap();
        assert_eq!(context.class(), Class::Remote, "{name}");
        assert!(!context.is_production() && context.is_writable());
    }
    for name in [
        "kind-acme",
        "k3d-acme",
        "docker-desktop",
        "orbstack",
        "minikube",
        "rancher-desktop",
        "colima",
    ] {
        assert_eq!(marked(name).get(name).unwrap().class(), Class::Local, "{name}");
    }
    for name in ["kind", "acme-kind-1", "minikube-prod"] {
        assert_eq!(marked(name).get(name).unwrap().class(), Class::Remote, "{name}");
    }
    let run = Run::new();
    let file = run.write("config", &one("kind-acme"));
    let set = set(r#"{"kind-acme": {"class": "production"}, "elsewhere": {"class": "local"}}"#);
    let contexts = run.files(&[&file], &[]).read(&set, now()).contexts;
    let context = contexts.get("kind-acme").unwrap();
    assert!(context.is_production());
    assert!(context.is_writable(), "asked about, not locked");
}

#[test]
fn a_contexts_settings_are_read() {
    let all = set(r#"{"shop": {
        "class": "remote", "writable": false, "displayName": " Shop ", "defaultNamespace": "payments",
        "accessibleNamespaces": ["payments", "shop"], "favouriteNamespaces": ["shop"],
        "terminalDirectory": "~/shop", "shells": false, "debugImage": "busybox", "nodeShellImage": "alpine",
        "nodeShell": true, "applyOnProduction": true, "metrics": "metricsServer",
        "charts": [
            {"title": " Requests ", "query": "sum(rate(requests_total{namespace=\"$namespace\"}[5m]))", "unit": "perSecond"},
            {"title": "No query"}, {"query": "up"}, {"title": "Up", "query": "up"}
        ],
        "prometheus": "monitoring/prometheus:9090", "loki": "logs", "tempo": "traces", "hidden": true
    }}"#);
    let expected = ContextSettings {
        class: Some(Class::Remote),
        is_class_unclear: false,
        writable: Some(false),
        display_name: Some("Shop".into()),
        default_namespace: Some("payments".into()),
        accessible_namespaces: vec!["payments".into(), "shop".into()],
        favourite_namespaces: vec!["shop".into()],
        terminal_directory: Some("~/shop".into()),
        shells: Some(false),
        debug_image: Some("busybox".into()),
        node_shell_image: Some("alpine".into()),
        node_shell: true,
        apply_on_production: true,
        metrics: Some(Metrics::Server),
        prometheus: Some("monitoring/prometheus:9090".into()),
        charts: vec![
            SavedChart {
                title: "Requests".into(),
                query: r#"sum(rate(requests_total{namespace="$namespace"}[5m]))"#.into(),
                unit: Some("perSecond".into()),
            },
            SavedChart { title: "Up".into(), query: "up".into(), unit: None },
        ],
        loki: Some("logs".into()),
        tempo: Some("traces".into()),
        is_hidden: true,
    };
    assert_eq!(all["shop"], expected);
    assert_eq!(set(r#"{"shop": {}}"#)["shop"], ContextSettings::default());
    assert!(settings::of_contexts(None).is_empty());

    // One that says "no" in a way it isn't said says no all the same.
    let odd = set(
        r#"{"shop": {"writable": "no", "shells": 0, "applyOnProduction": "yes", "class": "prod"}}"#,
    );
    let expected = ContextSettings {
        writable: Some(false),
        shells: Some(false),
        is_class_unclear: true,
        ..Default::default()
    };
    assert_eq!(odd["shop"], expected);
}

/// Whoever wrote it meant something by it; who wrote nothing didn't.
#[test]
fn a_class_that_is_none_is_unclear() {
    for (class, is_unclear) in [
        (r#""production""#, false),
        (r#""local""#, false),
        (r#""prod""#, true),
        (r#""Production""#, true),
        ("true", true),
        ("[]", true),
        (r#""""#, false),
        (r#""  ""#, false),
    ] {
        let set = set(&format!(r#"{{"shop": {{"class": {class}}}}}"#));
        assert_eq!(set["shop"].is_class_unclear, is_unclear, "{class}");
    }
    assert!(!set(r#"{"shop": {"writable": true}}"#)["shop"].is_class_unclear);
}

#[test]
fn a_context_is_shown_as_it_was_set() {
    let run = Run::new();
    let text = "contexts: [{name: shop, context: {cluster: c, user: u, namespace: shop}}]\n";
    let file = run.write("config", text);
    let mut files = run.files(&[&file], &[]);
    let read = |files: &mut Kubeconfigs, set: &BTreeMap<_, _>| files.read(set, now()).contexts;
    let plain = read(&mut files, &BTreeMap::new());
    let plain = plain.get("shop").unwrap();
    assert_eq!((plain.title(), plain.opens_in()), ("shop", Some("shop")));
    // Settings count at once, though the file is as it was.
    let set = set(
        r#"{"shop": {"displayName": "The shop", "defaultNamespace": "payments", "writable": false}}"#,
    );
    let own = read(&mut files, &set);
    let own = own.get("shop").unwrap();
    assert_eq!((own.title(), own.opens_in()), ("The shop", Some("payments")));
    assert!(!own.is_writable());
    assert!(own.is_same_way(plain));
}

#[test]
fn the_same_name_for_another_cluster_is_noticed() {
    let run = Run::new();
    // Always the same file, so that what is in it is what differs.
    let of = |server: &str, user: &str| {
        run.read(&format!(
            "clusters: [{{name: c, cluster: {{server: '{server}'}}}}]\n\
             contexts: [{{name: a, context: {{cluster: c, user: u}}}}]\nusers: [{{name: u, user: {user}}}]\n"
        ))
    };
    let before = of("https://a", "{token: ghp_fake}");
    let is_same = |now: Contexts| now.get("a").unwrap().is_same_way(before.get("a").unwrap());
    // The user of that file has a new token.
    assert!(is_same(of("https://a", "{token: ghp_other}")));
    assert!(!is_same(of("https://b", "{token: ghp_fake}")));
    assert!(!is_same(of("https://a", "{exec: {command: aws}}")));
}

/// `kubectl` leaves out a file that isn't there, and the next one's of that name counts.
#[test]
fn a_part_that_is_from_another_file_makes_it_another() {
    let context = "contexts: [{name: a, context: {cluster: c, user: u}}]\n";
    let cluster = "clusters: [{name: c, cluster: {server: 'https://a'}}]\n";
    let user = "users: [{name: u, user: {token: ghp_fake}}]\n";
    // The same to the letter but for the token, which nobody keeps.
    let others = format!("{context}{cluster}users: [{{name: u, user: {{token: ghp_other}}}}]\n");
    for (part, is_broken) in
        [(context, false), (cluster, false), (user, false), (cluster, true), (user, true)]
    {
        let run = Run::new();
        let own = run.write("own", part);
        let rest = [context, cluster, user].into_iter().filter(|it| *it != part);
        let rest = run.write("rest", &rest.collect::<String>());
        let others = run.write("others", &others);
        let mut files = run.files(&[&own, &rest, &others], &[]);
        let before = read_now(&mut files).contexts;
        let before = before.get("a").unwrap();
        let again = read_now(&mut files).contexts;
        assert!(again.get("a").unwrap().is_same_way(before));
        if is_broken {
            run.write("own", "{ a: [");
        } else {
            fs::remove_file(&own).unwrap();
        }
        // One that is gone may come back at once: some programs write that way.
        read_now(&mut files);
        let later = now() + Duration::from_secs(2);
        let now = files.read(&BTreeMap::new(), later).contexts;
        let now = now.get("a").unwrap();
        assert_eq!((&now.server, &now.auth), (&before.server, &before.auth));
        assert!(!now.is_same_way(before), "{part}");
    }
}

#[test]
fn contexts_are_grouped_and_hidden_ones_counted() {
    let run = Run::new();
    let text: String = ["kind-a", "dev", "live", "minikube", "eu", "old"]
        .map(|name| format!("- {{name: {name}, context: {{cluster: {name}, user: u}}}}\n"))
        .concat();
    let file = run.write("config", &format!("contexts:\n{text}current-context: eu\n"));
    let set = set(
        r#"{"live": {"class": "production"}, "old": {"hidden": true}, "minikube": {"hidden": true}}"#,
    );
    let contexts = run.files(&[&file], &[]).read(&set, now()).contexts;
    let show = |pinned: &[&str], shown: Option<&str>, all: bool| {
        let pinned: Vec<_> = pinned.iter().map(|&name| name.to_owned()).collect();
        let groups = contexts.groups(&pinned, shown, all);
        assert_eq!(groups.hidden, 2);
        let line = |(heading, contexts): &(Heading, Vec<&overterm_kube::Context>)| {
            let names: Vec<_> = contexts.iter().map(|context| &*context.name).collect();
            let heading = match heading {
                Heading::Pinned => "pinned",
                Heading::Of(Class::Production) => "production",
                Heading::Of(Class::Remote) => "remote",
                Heading::Of(Class::Local) => "local",
            };
            format!("{heading}: {}", names.join(" "))
        };
        groups.groups.iter().map(line).collect::<Vec<_>>().join("; ")
    };
    assert_eq!(show(&[], None, false), "production: live; remote: dev eu; local: kind-a");
    // In the order they were pinned in; one that is gone or hidden is passed over.
    let pinned = ["kind-a", "dev", "gone", "minikube", "dev"];
    assert_eq!(show(&pinned, None, false), "pinned: kind-a dev; production: live; remote: eu");
    // The one a person looks at stays, hidden or not.
    assert_eq!(
        show(&[], Some("old"), false),
        "production: live; remote: dev eu old; local: kind-a"
    );
    assert_eq!(
        show(&["minikube"], None, true),
        "pinned: minikube; production: live; remote: dev eu old; local: kind-a"
    );

    let first = |shown, last, pinned: &[&str]| {
        let pinned: Vec<_> = pinned.iter().map(|&name| name.to_owned()).collect();
        &*contexts.first(shown, last, &pinned).unwrap().name
    };
    assert_eq!(first(Some("live"), Some("dev"), &["kind-a"]), "live");
    assert_eq!(first(Some("gone"), Some("dev"), &["kind-a"]), "dev");
    assert_eq!(first(None, None, &["gone", "kind-a"]), "kind-a");
    assert_eq!(first(None, None, &[]), "eu", "kubectl's own");
    assert!(Contexts::default().first(None, None, &[]).is_none());
}
