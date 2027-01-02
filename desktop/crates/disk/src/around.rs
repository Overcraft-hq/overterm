//! What goes on in a folder that is about to go: what runs in it, which
//! containers mount it, whether a terraform is at work in its checkout. Asked
//! for a question and for the yes to it, never on the interface's thread. What
//! can't be told is said so: it is a reason to stay.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use overterm_activity::inside::{self, Wanted};
use overterm_activity::page::Census;
use overterm_activity::sampler::Sampler;
use overterm_activity::system::{self, System};
use overterm_activity::terraform;
use overterm_disk::caches;
use overterm_disk::place::{self, reaches};
use overterm_disk::reclaim::Live;
use overterm_disk::system::{Computer, Files as _};
use overterm_docker::endpoint::{Address, Endpoint};
use overterm_docker::engine::Engine;
use overterm_docker::models::DiskUsage;
use overterm_net::{Address as At, Limits, Net};
use overterm_platform::process::Environment;

/// Which engine is asked what it mounts, as the person set it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Docker {
    pub is_on: bool,
    /// Empty: the one that the terminal's `docker` reaches.
    pub endpoint: String,
    /// Empty: the one `docker` uses now.
    pub context: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Container {
    pub name: String,
    /// The folders of this computer that it has.
    pub mounts: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Terraform {
    pub said: String,
    /// `None`: the system doesn't tell.
    pub folder: Option<PathBuf>,
}

/// Whoever knows. Each of them waits: for a thread that may.
pub(crate) trait Around: Send + Sync + 'static {
    /// What works in one of these folders or has a file open there, by a
    /// reading no older than `within`. `None`: it wasn't read whole.
    fn inside(&self, folders: &[&Path], within: Duration) -> Option<Vec<String>>;

    /// `Err`: why they aren't known.
    fn containers(&self, docker: &Docker) -> Result<Vec<Container>, String>;

    /// What Docker's engine says that its own takes. `None`: it doesn't answer.
    fn sizes(&self, docker: &Docker) -> Option<caches::Docker>;

    /// Those that may write to a state. `None`: it couldn't be read.
    fn terraforms(&self) -> Option<Vec<Terraform>>;
}

/// This computer.
pub(crate) struct Here {
    pub sampler: Sampler,
    pub environment: Environment,
    pub home: PathBuf,
    /// A test's app: it knows of its own processes and of no engine.
    pub is_isolated: bool,
}

/// The files of every process are looked through for as long as this.
const LONGEST: Duration = Duration::from_secs(4);
const ENGINE: Duration = Duration::from_secs(3);
/// An engine looks through all of its own to say what it takes.
const COUNTING: Duration = Duration::from_secs(60);

impl Around for Here {
    fn inside(&self, folders: &[&Path], within: Duration) -> Option<Vec<String>> {
        let mut spelled = Vec::new();
        for folder in folders {
            // As it is called and as the system calls it. One that has no
            // letters for its name can't be looked for.
            spelled.push(folder.to_str()?.to_owned());
            spelled.push(Computer.real(folder).ok()?.to_str()?.to_owned());
        }
        spelled.dedup();
        let snapshot = self.sampler.census(within)?;
        let (context, nothing) = (self.sampler.context(), Arc::default());
        let census = Census::new(snapshot, context, nothing, TimeZone::UTC, None);
        let system: Arc<dyn System> = system::here();
        let wanted = Wanted { folders: spelled, with_tabs: true, is_isolated: self.is_isolated };
        let found = inside::read(&system, &census, &wanted, LONGEST);
        let name = |it: &inside::Inside| format!("{} (pid {})", it.row.name(), it.row.id().pid);
        // Some are reason enough, whether there are more or not.
        let is_told = found.is_whole || !found.inside.is_empty();
        is_told.then(|| found.inside.iter().map(name).collect())
    }

    fn containers(&self, docker: &Docker) -> Result<Vec<Container>, String> {
        if self.is_isolated {
            return Ok(Vec::new());
        }
        mounts(&docker.engine(&self.environment, &self.home), docker.is_on)
    }

    fn sizes(&self, docker: &Docker) -> Option<caches::Docker> {
        if self.is_isolated || !docker.is_on {
            return None;
        }
        let engine = reach(&docker.engine(&self.environment, &self.home), COUNTING).ok()??;
        let usage = futures::executor::block_on(async {
            engine.ping().await?;
            engine.disk_usage().await
        });
        Some(taken(&usage.ok()?))
    }

    fn terraforms(&self) -> Option<Vec<Terraform>> {
        if self.is_isolated {
            return Some(Vec::new());
        }
        let running = terraform::running(&system::here())?;
        let may_write = running.own.into_iter().filter(|it| it.command.may_lock());
        let all = may_write.map(|it| {
            let within = it.command.folder.as_deref().unwrap_or_default();
            Terraform { said: it.command.said(), folder: it.folder.map(|at| at.join(within)) }
        });
        Some(all.collect())
    }
}

impl Docker {
    fn engine(&self, environment: &Environment, home: &Path) -> Endpoint {
        let folder = environment.get("DOCKER_CONFIG").filter(|it| !it.is_empty());
        let folder = folder.map_or_else(|| home.join(".docker"), PathBuf::from);
        let (endpoint, context) = (self.endpoint.trim(), self.context.trim());
        if !endpoint.is_empty() {
            let (address, source) = (Endpoint::address_of(endpoint), "docker.endpoint".to_owned());
            return Endpoint { address, context: None, source };
        }
        let chosen = Some(context).filter(|it| !it.is_empty());
        chosen.and_then(|it| Endpoint::chosen(it, &folder)).unwrap_or_else(|| {
            let of = |name: &str| Some((name.to_owned(), environment.get(name)?.to_str()?.into()));
            let said = ["DOCKER_HOST", "DOCKER_CONTEXT"].iter().filter_map(|it| of(it));
            Endpoint::current(&said.collect::<BTreeMap<String, String>>(), &folder)
        })
    }
}

/// Nothing listens there: then there is no engine, and no container.
#[cfg(unix)]
fn is_silent(socket: &str) -> bool {
    use std::io::ErrorKind::{ConnectionRefused, NotFound};
    let answer = std::os::unix::net::UnixStream::connect(socket);
    answer.is_err_and(|error| matches!(error.kind(), NotFound | ConnectionRefused))
}

#[cfg(not(unix))]
fn is_silent(_: &str) -> bool {
    false
}

/// Whether nobody has made a pipe of this name: then no engine is there. Windows' pipes are
/// listed, not opened: whoever opens one takes a place at it.
#[cfg(windows)]
fn has_no_pipe(pipe: &str) -> bool {
    let name = pipe.strip_prefix(r"\\.\pipe\").filter(|it| !it.is_empty());
    let (Some(name), Ok(pipes)) = (name, std::fs::read_dir(r"\\.\pipe\")) else { return false };
    // One that can't be read may be it.
    pipes.into_iter().all(|it| it.is_ok_and(|it| !it.file_name().eq_ignore_ascii_case(name)))
}

#[cfg(not(windows))]
fn has_no_pipe(_: &str) -> bool {
    false
}

/// `Ok(None)`: there is no engine there. `Err`: why it can't be asked.
fn reach(engine: &Endpoint, longest: Duration) -> Result<Option<Engine>, String> {
    let address = match &engine.address {
        Address::Unix(socket) if is_silent(socket) => return Ok(None),
        Address::Unix(socket) => At::Unix(socket.into()),
        Address::Tcp { host, port } => {
            At::Tcp { host: host.clone(), port: u16::try_from(*port).unwrap_or(2375) }
        }
        Address::Unsupported(_) => return Ok(None),
        Address::Pipe(pipe) if has_no_pipe(pipe) => return Ok(None),
        Address::Pipe(pipe) => At::Pipe(pipe.clone()),
        Address::Ssh(_) => {
            return Err(format!(
                "Docker’s engine ({}) isn’t one Overterm asks here yet",
                engine.source
            ));
        }
    };
    let net = Net::new().map_err(|error| error.to_string())?;
    let limits = Limits { timeout: longest, ..Limits::default() };
    let transport = net.transport(address, "docker").limits(limits);
    Ok(Some(Engine::with_transport(engine.clone(), transport)))
}

fn taken(usage: &DiskUsage) -> caches::Docker {
    fn sum(sizes: impl Iterator<Item = i64>) -> u64 {
        sizes.filter_map(|it| u64::try_from(it).ok()).sum()
    }
    let images = || sum(usage.images.iter().flatten().map(|it| it.size));
    let layers = usage.layers_size.and_then(|it| u64::try_from(it).ok());
    let volumes = usage.volumes.iter().flatten().filter_map(|it| it.usage_data.as_ref());
    caches::Docker {
        // Images have layers in common: what these take is less than the sum.
        images: layers.unwrap_or_else(images),
        build_cache: sum(usage.build_cache.iter().flatten().map(|it| it.size)),
        containers: sum(usage.containers.iter().flatten().filter_map(|it| it.size_rw)),
        volumes: sum(volumes.map(|it| it.size)),
    }
}

fn mounts(endpoint: &Endpoint, is_on: bool) -> Result<Vec<Container>, String> {
    let Some(engine) = reach(endpoint, ENGINE)? else { return Ok(Vec::new()) };
    if !is_on {
        return Err(format!(
            "Docker is off in Settings and an engine may answer ({}): turn it on in Settings ▸ \
             Docker so Overterm can see what mounts it",
            endpoint.source
        ));
    }
    let late = "Docker didn’t list its containers: try again";
    let all = futures::executor::block_on(async {
        engine.ping().await?;
        engine.containers(true).await
    });
    let of = |it: overterm_docker::models::ContainerSummary| {
        let mounts = it.mounts.iter().flatten();
        let binds = mounts.filter(|it| it.kind.as_deref() == Some("bind"));
        let here = |it: &String| place::mounted(it, cfg!(windows));
        let mounts = binds.filter_map(|it| it.source.as_ref().and_then(here)).collect();
        Container { name: it.name(), mounts }
    };
    Ok(all.map_err(|error| format!("{late} ({error})"))?.into_iter().map(of).collect())
}

/// What goes on in one folder after the other, for one question or one yes.
pub(crate) struct Watching<'a> {
    around: &'a dyn Around,
    docker: &'a Docker,
    /// The checkouts that the page knows.
    checkouts: &'a [PathBuf],
    /// What was read is good for so long.
    young: Duration,
    /// Nothing ran in any of the folders then.
    quiet: Option<Timestamp>,
    beside: RefCell<Option<Beside>>,
}

/// What is the same for every folder.
struct Beside {
    at: Timestamp,
    containers: Result<Vec<Container>, String>,
    terraforms: Option<Vec<Terraform>>,
}

fn is_young(at: Timestamp, longest: Duration) -> bool {
    Duration::try_from(Timestamp::now().duration_since(at)).is_ok_and(|it| it < longest)
}

impl<'a> Watching<'a> {
    /// For a question about these: one look at all of them, where nothing runs
    /// in any.
    pub fn over(
        folders: &[&Path],
        around: &'a dyn Around,
        docker: &'a Docker,
        checkouts: &'a [PathBuf],
    ) -> Self {
        let young = Duration::from_secs(5);
        let at = Timestamp::now();
        let is_quiet =
            around.inside(folders, Duration::from_secs(1)).is_some_and(|it| it.is_empty());
        let quiet = is_quiet.then_some(at);
        Self { around, docker, checkouts, young, quiet, beside: RefCell::default() }
    }

    /// For a yes: everything anew before each.
    pub fn anew(around: &'a dyn Around, docker: &'a Docker, checkouts: &'a [PathBuf]) -> Self {
        let (young, quiet) = (Duration::ZERO, None);
        Self { around, docker, checkouts, young, quiet, beside: RefCell::default() }
    }

    pub fn live(&self, folder: &Path) -> Live {
        let quiet = self.quiet.filter(|at| is_young(*at, self.young));
        let (at, processes) = match quiet {
            Some(at) => (at, Some(Vec::new())),
            None => (Timestamp::now(), self.around.inside(&[folder], Duration::ZERO)),
        };
        let mut beside = self.beside.borrow_mut();
        if !beside.as_ref().is_some_and(|it| is_young(it.at, self.young)) {
            *beside = None;
        }
        let beside = beside.get_or_insert_with(|| Beside {
            at: Timestamp::now(),
            containers: self.around.containers(self.docker),
            terraforms: self.around.terraforms(),
        });
        let mounts = |it: &&Container| it.mounts.iter().any(|at| reaches(&Computer, at, folder));
        let (mounted_by, mounts_unknown) = match &beside.containers {
            Ok(all) => (all.iter().filter(mounts).map(|it| it.name.clone()).collect(), None),
            Err(why) => (Vec::new(), Some(why.clone())),
        };
        Live {
            at: at.min(beside.at),
            processes,
            mounted_by,
            mounts_unknown,
            writes: self.writes(folder, beside.terraforms.as_deref()),
        }
    }

    /// The terraform that runs in the folder's checkout, or may.
    fn writes(&self, folder: &Path, all: Option<&[Terraform]>) -> Option<String> {
        let checkouts = self.checkouts.iter().filter(|it| folder.starts_with(it));
        let checkout = checkouts.max_by_key(|it| it.components().count())?;
        let Some(all) = all else { return Some("what runs couldn’t be read".to_owned()) };
        all.iter().find_map(|it| match &it.folder {
            Some(at) => at.starts_with(checkout).then(|| it.said.clone()),
            None => Some(format!("{}, somewhere on this computer", it.said)),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::net::TcpListener;
    use std::sync::Mutex;

    use super::*;

    /// Says what it is told to, and counts how often it is asked.
    #[derive(Default)]
    struct Told {
        inside: Mutex<Vec<Vec<PathBuf>>>,
        busy: Option<PathBuf>,
        containers: Vec<Container>,
        terraforms: Vec<Terraform>,
    }

    impl Around for Told {
        fn sizes(&self, _: &Docker) -> Option<caches::Docker> {
            None
        }

        fn inside(&self, folders: &[&Path], _: Duration) -> Option<Vec<String>> {
            self.inside.lock().unwrap().push(folders.iter().map(|it| it.to_path_buf()).collect());
            let is_busy = folders.iter().any(|it| Some(*it) == self.busy.as_deref());
            Some(is_busy.then(|| "node (pid 1)".to_owned()).into_iter().collect())
        }

        fn containers(&self, docker: &Docker) -> Result<Vec<Container>, String> {
            if docker.is_on { Ok(self.containers.clone()) } else { Err("it is off".to_owned()) }
        }

        fn terraforms(&self) -> Option<Vec<Terraform>> {
            Some(self.terraforms.clone())
        }
    }

    fn on() -> Docker {
        Docker { is_on: true, ..Docker::default() }
    }

    #[test]
    fn quiet_folders_are_looked_at_once_for_the_question_and_each_for_the_yes() {
        let folder = tempfile::tempdir().unwrap();
        let (one, two) = (folder.path().join("one"), folder.path().join("two"));
        for it in [&one, &two] {
            std::fs::create_dir(it).unwrap();
        }
        let docker = on();
        let told = Told::default();
        let question = Watching::over(&[&one, &two], &told, &docker, &[]);
        assert_eq!(question.live(&one).processes, Some(Vec::new()));
        assert_eq!(question.live(&two).processes, Some(Vec::new()));
        assert_eq!(told.inside.lock().unwrap().len(), 1);
        let yes = Watching::anew(&told, &docker, &[]);
        assert_eq!(yes.live(&one).processes, Some(Vec::new()));
        assert_eq!(yes.live(&two).processes, Some(Vec::new()));
        assert_eq!(told.inside.lock().unwrap().len(), 3);
        // Of several, only the one that something runs in stays.
        let told = Told { busy: Some(two.clone()), ..Told::default() };
        let question = Watching::over(&[&one, &two], &told, &docker, &[]);
        assert_eq!(question.live(&one).processes, Some(Vec::new()));
        assert_eq!(question.live(&two).processes, Some(vec!["node (pid 1)".to_owned()]));
    }

    #[test]
    fn what_mounts_it_and_a_terraform_in_its_checkout_are_told() {
        let folder = tempfile::tempdir().unwrap();
        let shop = Computer.real(folder.path()).unwrap().join("shop");
        let dist = shop.join("dist");
        std::fs::create_dir_all(&dist).unwrap();
        let checkouts = [shop.clone()];
        let container = Container { name: "web-1".to_owned(), mounts: vec![shop.clone()] };
        let apply = |folder: Option<&Path>| Terraform {
            said: "terraform apply".to_owned(),
            folder: folder.map(Path::to_owned),
        };
        let docker = on();
        let mut told = Told { containers: vec![container], ..Told::default() };
        let live = Watching::anew(&told, &docker, &checkouts).live(&dist);
        assert_eq!((live.mounted_by, live.writes), (vec!["web-1".to_owned()], None));
        let off = Docker::default();
        let live = Watching::anew(&told, &off, &checkouts).live(&dist);
        assert_eq!(live.mounts_unknown.as_deref(), Some("it is off"));
        for (at, is_told) in [
            (Some(shop.join("infra")), true),
            (Some(folder.path().join("elsewhere")), false),
            (None, true),
        ] {
            told.terraforms = vec![apply(at.as_deref())];
            let live = Watching::anew(&told, &docker, &checkouts).live(&dist);
            assert_eq!(live.writes.is_some(), is_told, "{at:?}");
        }
    }

    #[test]
    fn the_engine_that_the_person_set_is_asked() {
        let home = tempfile::tempdir().unwrap();
        let environment = Environment::empty().with("DOCKER_HOST", "tcp://10.0.0.1:2375");
        let source = |docker: &Docker| docker.engine(&environment, home.path()).source;
        assert_eq!(source(&on()), "DOCKER_HOST");
        let own = Docker { endpoint: " tcp://127.0.0.1:1 ".to_owned(), ..on() };
        assert_eq!(source(&own), "docker.endpoint");
        assert_eq!(own.engine(&environment, home.path()).host(), "tcp://127.0.0.1:1");
        let context = Docker { context: "default".to_owned(), ..on() };
        assert_eq!(source(&context), "docker.context");
    }

    #[test]
    fn an_engine_says_what_its_containers_mount_and_its_own_takes() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for connection in listener.incoming().take(4) {
                let mut connection = connection.unwrap();
                let mut lines = BufReader::new(connection.try_clone().unwrap()).lines();
                let first = lines.next().unwrap().unwrap();
                while lines.next().is_some_and(|it| it.is_ok_and(|it| !it.is_empty())) {}
                let body = if first.contains("_ping") {
                    "OK"
                } else if first.contains("system/df") {
                    r#"{"LayersSize":900,"Images":[{"Id":"i","Size":700,"Created":1}],
                        "Containers":[{"Id":"a","SizeRw":5},{"Id":"b"}],
                        "Volumes":[{"Name":"v","Driver":"local","Mountpoint":"/x","UsageData":{"Size":40,"RefCount":1}},
                            {"Name":"w","Driver":"local","Mountpoint":"/x","UsageData":{"Size":-1,"RefCount":-1}}],
                        "BuildCache":[{"ID":"c","Size":8}]}"#
                } else {
                    r#"[{"Id":"a","Names":["/web-1"],"Image":"web","State":"running","Status":"Up","Created":1,"Mounts":[
                        {"Type":"bind","Source":"/work/shop","Destination":"/app"},
                        {"Type":"volume","Source":"/var/lib/x","Destination":"/data"}]}]"#
                };
                let length = body.len();
                let head = "HTTP/1.1 200 OK\r\nConnection: close\r\nAPI-Version: 1.44\r\n";
                let _ = write!(connection, "{head}Content-Length: {length}\r\n\r\n{body}");
            }
        });
        let engine = Endpoint {
            address: Endpoint::address_of(&format!("tcp://127.0.0.1:{port}")),
            context: None,
            source: "a test".to_owned(),
        };
        let web = Container { name: "web-1".to_owned(), mounts: vec!["/work/shop".into()] };
        assert_eq!(mounts(&engine, true), Ok(vec![web]));
        let engine_there = reach(&engine, ENGINE).unwrap().unwrap();
        let usage = futures::executor::block_on(engine_there.disk_usage()).unwrap();
        let wanted = caches::Docker { images: 900, build_cache: 8, containers: 5, volumes: 40 };
        assert_eq!(taken(&usage), wanted);
        // Off, it isn't asked.
        assert!(mounts(&engine, false).unwrap_err().contains("turn it on"));
    }

    #[cfg(unix)]
    #[test]
    fn no_socket_is_no_engine_and_a_silent_one_isnt_known() {
        let folder = tempfile::tempdir().unwrap();
        let socket = folder.path().join("docker.sock");
        let engine = Endpoint {
            address: Address::Unix(socket.to_str().unwrap().to_owned()),
            context: None,
            source: "a test".to_owned(),
        };
        assert_eq!(mounts(&engine, false), Ok(Vec::new()));
        let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        assert!(mounts(&engine, true).unwrap_err().contains("didn’t list"));
    }

    /// An engine behind a pipe of the test's own, whose container mounts `source`.
    #[cfg(windows)]
    fn behind_a_pipe(name: &str, source: &str) -> (Endpoint, tokio::runtime::Runtime) {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        use tokio::net::windows::named_pipe::ServerOptions;

        let pipe = format!(r"\\.\pipe\overterm-test-{name}-{}", std::process::id());
        let all = format!(
            r#"[{{"Id":"a","Names":["/web-1"],"Image":"web","State":"running","Status":"Up","Created":1,
                "Mounts":[{{"Type":"bind","Source":"{source}","Destination":"/app"}},
                    {{"Type":"bind","Source":"/var/run/docker.sock","Destination":"/s"}}]}}]"#
        );
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let mut server = {
            let _entered = runtime.enter();
            ServerOptions::new().first_pipe_instance(true).create(&pipe).unwrap()
        };
        let named = pipe.clone();
        runtime.spawn(async move {
            while server.connect().await.is_ok() {
                let next = ServerOptions::new().create(&named).unwrap();
                let (mut client, all) = (std::mem::replace(&mut server, next), all.clone());
                tokio::spawn(async move {
                    let mut asked = Vec::new();
                    while !asked.ends_with(b"\r\n\r\n") {
                        let Ok(byte) = client.read_u8().await else { return };
                        asked.push(byte);
                    }
                    let is_ping = String::from_utf8_lossy(&asked).contains("_ping");
                    let body = if is_ping { "OK" } else { all.as_str() };
                    let head = "HTTP/1.1 200 OK\r\nConnection: close\r\nAPI-Version: 1.44\r\n";
                    let answer = format!("{head}Content-Length: {}\r\n\r\n{body}", body.len());
                    let _ = client.write_all(answer.as_bytes()).await;
                    // What is written is gone with the pipe unless it was read.
                    let _ = client.read_u8().await;
                });
            }
        });
        let address = Address::Pipe(pipe);
        (Endpoint { address, context: None, source: "a test".to_owned() }, runtime)
    }

    #[cfg(windows)]
    #[test]
    fn an_engine_behind_a_pipe_is_asked_and_none_is_none() {
        let nobody = Endpoint {
            address: Address::Pipe(r"\\.\pipe\overterm-test-nobody-made-it".to_owned()),
            context: None,
            source: "a test".to_owned(),
        };
        assert_eq!(mounts(&nobody, true), Ok(Vec::new()));
        assert!(!has_no_pipe(r"\\elsewhere\pipe\docker_engine"));
        let (engine, _runtime) = behind_a_pipe("mounts", "/run/desktop/mnt/host/c/code/shop");
        let web = Container { name: "web-1".to_owned(), mounts: vec![r"C:\code\shop".into()] };
        assert_eq!(mounts(&engine, true), Ok(vec![web]));
        // Off, it isn't asked.
        assert!(mounts(&engine, false).unwrap_err().contains("turn it on"));
    }

    #[test]
    fn an_engine_behind_ssh_isnt_asked_from_here() {
        let engine = Endpoint {
            address: Endpoint::address_of("ssh://me@nowhere.invalid"),
            context: None,
            source: "a test".to_owned(),
        };
        assert!(mounts(&engine, true).unwrap_err().contains("isn’t one Overterm asks here"));
    }

    /// By what this computer really says of a program that works in a folder.
    #[test]
    fn who_works_in_a_folder_is_found_on_this_computer() {
        let folder = tempfile::tempdir().unwrap();
        let (busy, quiet) = (folder.path().join("busy"), folder.path().join("quiet"));
        for it in [&busy, &quiet] {
            std::fs::create_dir(it).unwrap();
        }
        let here = Here {
            sampler: Sampler::new(Arc::new(overterm_activity::made::Bullets), || {}),
            environment: Environment::empty(),
            home: folder.path().to_owned(),
            is_isolated: false,
        };
        let mut waits = std::process::Command::new(if cfg!(windows) { "cmd.exe" } else { "sh" });
        let words = if cfg!(windows) { ["/c", "set /p line="] } else { ["-c", "read line; :"] };
        let mut child = waits
            .args(words)
            .current_dir(&busy)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let found = here.inside(&[&busy], Duration::ZERO);
        let none = here.inside(&[&quiet], Duration::ZERO);
        drop(child.stdin.take());
        child.wait().unwrap();
        let mark = format!("(pid {})", child.id());
        assert!(
            found.as_ref().is_some_and(|it| it.iter().any(|it| it.ends_with(&mark))),
            "{found:?}"
        );
        assert_eq!(none, Some(Vec::new()));
    }
}
