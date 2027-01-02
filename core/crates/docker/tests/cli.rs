//! The `docker` CLI as Overterm runs it, against a stand-in of the test's
//! own: a script that writes down what it was asked and answers with what
//! Swift's answers give the readers. Never the real `docker`.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use overterm_answers::load;
use overterm_docker::builds::{BuildDetail, BuildRecord, Update};
use overterm_docker::cli::{self, Cli, CliError, Output};
use overterm_docker::compose::ComposeConfig;
use overterm_docker::endpoint::Endpoint;
use overterm_docker::facts;
use overterm_docker::runtime::{Runtime, Status};
use overterm_docker::scout::{Failure, Report};
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Cancel, Processes};
use overterm_platform::{App, Platform};

/// The first case's `output` whose answer isn't null.
fn output(name: &str) -> String {
    let answers = load("docker", name);
    let case = answers.cases().iter().find(|it| !it.answer.is_null()).expect("a case");
    case.input["output"].as_str().expect("an output").to_owned()
}

fn progress_lines() -> Vec<String> {
    let answers = load("docker", "build-progress");
    let lines = &answers.cases()[0].input["lines"];
    lines.as_array().unwrap().iter().map(|it| it.as_str().unwrap().to_owned()).collect()
}

const SCRIPT: &str = r#"#!/bin/sh
here=$(dirname "$0")
printf '%s|%s|%s|%s|%s\n' "$*" "$DOCKER_CONTEXT" "${PATH%%:*}" "$OVERTERM_HELPER" "$(pwd -P)" >> "$here/asked"
case "$*" in
  *"-p broken"*) echo 'service "web" refers to undefined volume data: invalid compose project' >&2; exit 1;;
  *--profiles*) printf 'prod\ndev\n\ndev\n'; exit 0;;
  *--no-env-resolution*)
    if [ -e "$here/old-compose" ]; then echo "unknown flag: --no-env-resolution" >&2; exit 1; fi
    cat "$here/compose.json"; exit 0;;
  compose*config*) cat "$here/compose.json"; exit 0;;
  "buildx history ls --format json") cat "$here/records"; exit 0;;
  "buildx history inspect"*--format*) echo "ERROR: unknown flag: --format" >&2; exit 1;;
  "buildx history inspect"*) cat "$here/plain"; exit 0;;
  "buildx history logs"*) cat "$here/progress" >&2; exit 0;;
  *local://signed-out) echo "Log in with your Docker ID to use Docker Scout" >&2; exit 1;;
  *local://slow) exec /bin/sleep 30;;
  "scout cves"*)
    printf '    i New version 1.18.1 available\n    v SBOM of image already cached, 212 packages indexed\n' >&2
    cat "$here/report"; exit 0;;
  "buildx imagetools inspect nginx:1.27") printf 'Name:      docker.io/library/nginx:1.27\nDigest:    sha256:%s\n' "$(printf 'a%.0s' $(seq 64))"; exit 0;;
  "buildx imagetools inspect ghcr.io/x/y:1") echo 'ERROR: dial tcp: lookup ghcr.io: i/o timeout' >&2; exit 1;;
  "buildx imagetools inspect odd:1") echo 'nothing'; exit 0;;
  "desktop status --format json") echo '{"Status":"running"}'; exit 0;;
  failing) for n in 1 2 3 4 5 6; do echo "line $n" >&2; done; exit 3;;
  echo) printf 'one\ntwo\nthree'; exit 0;;
esac
echo "unknown: $*" >&2
exit 64
"#;

struct World {
    folder: PathBuf,
    processes: Processes,
    platform: Platform,
    _temporary: tempfile::TempDir,
}

impl World {
    fn new() -> World {
        use std::os::unix::fs::PermissionsExt;
        let temporary = tempfile::tempdir().unwrap();
        let folder = temporary.path().canonicalize().unwrap();
        let bin = folder.join("bin");
        std::fs::create_dir(&bin).unwrap();
        for (name, script) in [("docker", SCRIPT), ("colima", "#!/bin/sh\nexit 1\n")] {
            std::fs::write(bin.join(name), script).unwrap();
            std::fs::set_permissions(bin.join(name), PermissionsExt::from_mode(0o755)).unwrap();
        }
        std::fs::write(bin.join("compose.json"), output("compose-config")).unwrap();
        std::fs::write(bin.join("records"), output("build-records")).unwrap();
        std::fs::write(bin.join("plain"), output("build-detail-plain")).unwrap();
        std::fs::write(bin.join("report"), output("scout-report")).unwrap();
        std::fs::write(bin.join("progress"), progress_lines().join("\n") + "\n").unwrap();
        World {
            folder,
            processes: Processes::new(Guard::Nobody).unwrap(),
            platform: Platform::isolated(App::OVERTERM).unwrap(),
            _temporary: temporary,
        }
    }

    fn cli(&self, tool: &str, endpoint: Option<&Endpoint>) -> Cli {
        Cli::new(
            &self.processes,
            self.folder.join("bin").join(tool),
            endpoint,
            &self.platform.environment(),
            &self.folder,
        )
    }

    fn asked(&self) -> Vec<Vec<String>> {
        std::fs::read_to_string(self.folder.join("bin/asked"))
            .unwrap_or_default()
            .lines()
            .map(|it| it.split('|').map(str::to_owned).collect())
            .collect()
    }
}

fn context(name: &str) -> Endpoint {
    Endpoint {
        address: Endpoint::address_of("unix:///nowhere/docker.sock"),
        context: Some(name.to_owned()),
        source: format!("context {name}"),
    }
}

#[test]
fn it_is_found_where_the_installers_put_it() {
    let home = Path::new("/Users/x");
    assert_eq!(
        cli::folders(home, Some("/usr/bin::/usr/local/bin")),
        [
            "/usr/bin",
            "/usr/local/bin",
            "/opt/homebrew/bin",
            "/Users/x/.docker/bin",
            "/Users/x/.orbstack/bin",
            "/Applications/Docker.app/Contents/Resources/bin",
            "/Users/x/.rd/bin",
            "/opt/podman/bin",
        ]
    );
    let found =
        cli::locate("docker", home, None, |it| it == Path::new("/Users/x/.orbstack/bin/docker"));
    assert_eq!(found.as_deref(), Some(Path::new("/Users/x/.orbstack/bin/docker")));
    assert_eq!(cli::locate("docker", home, None, |_| false), None);
    let plugin = Path::new("/Users/x/.docker/cli-plugins/docker-scout");
    assert!(cli::has_plugin("scout", home, Path::new("/elsewhere"), |it| it == plugin));
    assert!(!cli::has_plugin("mcp", home, Path::new("/elsewhere"), |it| it == plugin));

    let world = World::new();
    assert!(cli::is_executable(&world.folder.join("bin/docker")));
    assert!(!cli::is_executable(&world.folder.join("bin/records")), "not executable");
    assert!(!cli::is_executable(&world.folder.join("bin")), "a folder");
}

#[test]
fn it_is_told_the_engine_its_folder_and_that_it_is_overterms() {
    let world = World::new();
    let docker = world.cli("docker", Some(&context("colima")));
    let said = docker
        .run(&["echo".to_owned()], None, &[0], Duration::from_secs(10), None, &Cancel::new())
        .unwrap();
    assert_eq!(said, "one\ntwo\nthree");
    let asked = world.asked();
    let bin = world.folder.join("bin").to_string_lossy().into_owned();
    let home = world.folder.to_string_lossy().into_owned();
    assert_eq!(asked[0], ["echo", "colima", bin.as_str(), "docker-cli", home.as_str()]);

    let error = docker
        .run(
            &["what".to_owned()],
            Some(&world.folder.join("bin")),
            &[0],
            Duration::from_secs(10),
            None,
            &Cancel::new(),
        )
        .unwrap_err();
    assert_eq!(error, CliError::Exited { status: 64, stderr: "unknown: what\n".to_owned() });
    assert_eq!(world.asked()[1][4], bin, "in the folder it was given");
    assert_eq!(error.to_string(), "unknown: what");
}

#[test]
fn composes_config_is_asked_without_env_files_contents_where_compose_can() {
    let world = World::new();
    let docker = world.cli("docker", None);
    let arguments = ComposeConfig::arguments(&[]);
    let read = |docker: &Cli| {
        docker.compose_config(&arguments, None, Duration::from_secs(10), &Cancel::new())
    };
    let json = read(&docker).unwrap();
    assert_eq!(ComposeConfig::parse(&json), ComposeConfig::parse(&output("compose-config")));
    assert!(ComposeConfig::parse(&json).is_ok());
    assert_eq!(world.asked().len(), 1);
    assert!(world.asked()[0][0].ends_with("config --format json --no-env-resolution"));

    std::fs::write(world.folder.join("bin/old-compose"), "").unwrap();
    assert!(ComposeConfig::parse(&read(&docker).unwrap()).is_ok());
    let asked = world.asked();
    assert_eq!(asked.len(), 3, "asked again without the flag");
    assert_eq!(asked[2][0], "compose config --format json");
}

#[test]
fn buildxs_history_is_read_by_the_builds_readers() {
    let world = World::new();
    let docker = world.cli("docker", None);
    let records = docker.build_records(&Cancel::new()).unwrap();
    assert_eq!(records, BuildRecord::parse(&output("build-records")));
    assert!(!records.is_empty());

    // buildx 0.20 refuses `--format`: its plain table is read.
    let detail = docker.build_detail("default/default/abc", &Cancel::new());
    assert_eq!(detail, BuildDetail::parse_plain(&output("build-detail-plain")));
    assert!(detail.is_some());
    let asked: Vec<String> = world.asked().into_iter().map(|it| it[0].clone()).collect();
    assert_eq!(
        asked[1..],
        [
            "buildx history inspect default/default/abc --format json",
            "buildx history inspect default/default/abc"
        ]
    );

    let heard: Arc<Mutex<Vec<Update>>> = Arc::default();
    let keeping = heard.clone();
    docker
        .build_log("abc", &Cancel::new(), move |updates| {
            keeping.lock().unwrap().extend(updates);
        })
        .unwrap();
    let statuses =
        heard.lock().unwrap().iter().filter(|it| matches!(it, Update::Status(_))).count();
    assert_eq!(statuses, progress_lines().iter().filter(|it| it.starts_with('{')).count());
}

#[test]
fn lines_come_whole_and_a_failure_says_the_last_four() {
    let world = World::new();
    let docker = world.cli("docker", None);
    let heard: Arc<Mutex<Vec<String>>> = Arc::default();
    let keeping = heard.clone();
    let error = docker
        .lines(&["failing".to_owned()], Output::Stderr, &[0], &Cancel::new(), move |lines| {
            keeping.lock().unwrap().extend(lines);
        })
        .unwrap_err();
    assert_eq!(heard.lock().unwrap().len(), 6);
    assert_eq!(
        error,
        CliError::Exited { status: 3, stderr: "line 3\nline 4\nline 5\nline 6".to_owned() }
    );

    let heard: Arc<Mutex<Vec<String>>> = Arc::default();
    let keeping = heard.clone();
    docker
        .lines(&["echo".to_owned()], Output::Stdout, &[0], &Cancel::new(), move |lines| {
            keeping.lock().unwrap().extend(lines);
        })
        .unwrap();
    assert_eq!(*heard.lock().unwrap(), ["one", "two", "three"], "the half line at the end too");
}

#[test]
fn a_scan_is_read_and_its_failures_said_as_scout_means_them() {
    let world = World::new();
    let docker = world.cli("docker", None);
    let progress: Arc<Mutex<Vec<String>>> = Arc::default();
    let keeping = progress.clone();
    let scanned = docker.scout(
        "shop/web:1",
        Some("linux/arm64"),
        Duration::from_secs(20),
        move |line| keeping.lock().unwrap().push(line),
        &Cancel::new(),
    );
    let report = scanned.expect("not cancelled").expect("a report");
    let mut expected = Report::parse(&output("scout-report")).unwrap();
    expected.packages_indexed = Some(212);
    assert_eq!(report, expected);
    assert!(!progress.lock().unwrap().is_empty());
    assert_eq!(
        world.asked()[0][0],
        "scout cves --format sarif --platform linux/arm64 local://shop/web:1"
    );

    let scan = |image: &str, timeout: u64, cancel: &Cancel| {
        docker.scout(image, None, Duration::from_secs(timeout), |_| {}, cancel)
    };
    assert_eq!(scan("signed-out", 20, &Cancel::new()), Some(Err(Failure::SignedOut)));
    assert_eq!(scan("slow", 1, &Cancel::new()), Some(Err(Failure::TimedOut { minutes: 1 })));

    let cancel = Cancel::new();
    let cancelling = cancel.clone();
    let started = Instant::now();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        cancelling.cancel();
    });
    assert_eq!(scan("slow", 20, &cancel), None, "cancelled");
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_runtimes_own_word_on_whether_it_is_up() {
    let world = World::new();
    let locate = |tool: &str, endpoint: Option<&Endpoint>| {
        let path = world.folder.join("bin").join(tool);
        cli::is_executable(&path).then(|| {
            Cli::new(&world.processes, path, endpoint, &world.platform.environment(), &world.folder)
        })
    };
    let desktop = context("desktop-linux");
    let status = |runtime| cli::runtime_status(runtime, Some(&desktop), locate, &Cancel::new());
    assert_eq!(status(Runtime::DockerDesktop), Status::Running);
    assert_eq!(world.asked()[0][1], "desktop-linux", "docker is told the engine");
    // Colima exits 1 while stopped, silent.
    assert_eq!(status(Runtime::Colima), Status::Stopped);
    assert_eq!(status(Runtime::OrbStack), Status::Unknown, "no orb here");
    assert_eq!(status(Runtime::Engine), Status::Unknown);
}

#[test]
fn a_projects_facts_are_what_its_files_say() {
    let world = World::new();
    let docker = world.cli("docker", None);
    let files = ["/w/shop/compose.yaml".to_owned()];
    let read = |name: &str, docker: &Cli| {
        let arguments = facts::arguments(name, &files, None);
        facts::read(docker, &arguments, &world.folder, Duration::from_secs(10), &Cancel::new())
    };
    let shop = read("shop", &docker);
    let expected = facts::from_config(&output("compose-config")).unwrap();
    assert_eq!(
        (&shop.watched, &shop.built, &shop.contexts),
        (&expected.watched, &expected.built, &expected.contexts)
    );
    assert_eq!(shop.profiles, ["dev", "prod"]);
    assert_eq!((shop.problem, shop.passing), (None, false));
    let asked: Vec<String> = world.asked().into_iter().map(|it| it[0].clone()).collect();
    assert_eq!(
        asked,
        [
            "compose -p shop -f /w/shop/compose.yaml config --format json --no-env-resolution",
            "compose -p shop -f /w/shop/compose.yaml config --profiles --no-env-resolution",
        ]
    );

    let broken = read("broken", &docker);
    assert_eq!(
        broken.problem.as_deref(),
        Some("service \"web\" refers to undefined volume data: invalid compose project")
    );
    assert!(!broken.passing, "the files' problem stands until they change");
    assert_eq!(broken.built, None);

    let missing = Cli::new(
        &world.processes,
        world.folder.join("bin/none"),
        None,
        &world.platform.environment(),
        &world.folder,
    );
    let gone = read("shop", &missing);
    assert!(gone.passing, "no docker may pass: asked again");
    assert!(gone.problem.is_some());
}

#[test]
fn a_registry_is_asked_through_buildx() {
    use overterm_docker::image_updates::UpdateFailure;
    let world = World::new();
    let docker = world.cli("docker", None);
    let named = docker.imagetools("nginx:1.27", "docker.io", &Cancel::new()).unwrap();
    assert_eq!(named.digest, format!("sha256:{}", "a".repeat(64)));
    assert_eq!(
        docker.imagetools("ghcr.io/x/y:1", "ghcr.io", &Cancel::new()),
        Err(UpdateFailure::Unreachable("ghcr.io didn't answer.".into()))
    );
    assert_eq!(
        docker.imagetools("odd:1", "docker.io", &Cancel::new()),
        Err(UpdateFailure::Reason("buildx's answer couldn't be read.".into()))
    );
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        docker.imagetools("nginx:1.27", "docker.io", &cancel),
        Err(UpdateFailure::Cancelled)
    );
}
