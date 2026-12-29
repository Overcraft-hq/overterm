//! Who may connect to a unix socket on Windows, asked of Windows itself.
//!
//! Whoever may write to the socket's file (`WD`), as Microsoft says of it:
//! <https://devblogs.microsoft.com/commandline/af_unix-comes-to-windows/>. The rights
//! on the folder it is in decide nothing, but the file takes them over as it is made.
//! An administrator connects to any, and can read the person's kubeconfig as well.
//!
//! Three try each socket: this process, which is an administrator's on GitHub's
//! machine; one with the same user's token without that part; and another user.
//! That is `LOCAL SERVICE`, which every Windows has and which may do no more than any
//! user, by a scheduled task that is removed right after: no account is made.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use overterm_platform::{Folder, is_ours_alone};
use socket2::{Domain, SockAddr, Socket, Type};

use super::real::connect;

/// Set by a workflow, for GitHub's machines alone.
const ASKED: &str = "OVERTERM_TEST_OTHER_USERS";

const LOCAL_SERVICE: &str = "S-1-5-19";

/// Rights for everybody, whose name is another one in each language.
fn everybody(rights: &str) -> String {
    format!("*S-1-1-0:{rights}")
}

#[track_caller]
fn run(program: &str, arguments: &[&str]) -> String {
    let run = Command::new(program).args(arguments).output().unwrap();
    let said = String::from_utf8_lossy(&run.stdout).into_owned();
    let why = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success(), "{program} {arguments:?}: {said}{why}");
    said
}

/// `/L` is for the file itself: a socket's can't be opened as another is.
#[track_caller]
fn icacls(path: &Path, arguments: &[&str]) {
    run("icacls", &[&[path.to_str().unwrap()], arguments, &["/L"]].concat());
}

fn listens(path: &Path) -> Socket {
    let socket = Socket::new(Domain::UNIX, Type::STREAM, None).unwrap();
    socket.bind(&SockAddr::unix(path).unwrap()).unwrap();
    socket.listen(8).unwrap();
    socket
}

/// A line for each path of `all`: whether it takes a connection.
fn tries(all: &str) -> String {
    let one = |path: &str| match connect(Path::new(path)) {
        Ok(_) => "open\n".to_owned(),
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => "refused\n".into(),
        Err(error) => format!("{error}\n"),
    };
    all.lines().map(one).collect()
}

/// What another process is started as, a copy of this one: it finds what to try
/// beside it, and writes there what came of it.
#[test]
#[ignore = "what the next one starts as somebody else"]
fn tries_for_somebody_else() {
    let folder = std::env::current_exe().unwrap().parent().unwrap().to_owned();
    let said = tries(&std::fs::read_to_string(folder.join("tries")).unwrap());
    std::fs::write(folder.join("coming"), said).unwrap();
    std::fs::rename(folder.join("coming"), folder.join("said")).unwrap();
}

/// Has a copy of this program try, in a folder it may write to. `starts` is given its
/// command line.
fn somebody_else(folder: &Path, tries: &str, starts: impl FnOnce(&str)) -> String {
    std::fs::create_dir(folder).unwrap();
    icacls(folder, &["/grant", &everybody("(OI)(CI)(M)")]);
    let program = folder.join("tries.exe");
    std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
    std::fs::write(folder.join("tries"), tries).unwrap();
    let test = "proxy::tests::rights::tries_for_somebody_else";
    starts(&format!("{} --ignored --exact {test}", program.display()));
    let since = Instant::now();
    loop {
        if let Ok(said) = std::fs::read_to_string(folder.join("said")) {
            return said;
        }
        assert!(since.elapsed() < Duration::from_secs(60), "it never said anything");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Removes the folder, and the task, whatever came of the test.
struct Leaves(PathBuf, String);

impl Drop for Leaves {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
        let _ = Command::new("schtasks").args(["/delete", "/f", "/tn", &self.1]).output();
    }
}

#[test]
fn whoever_may_write_to_a_sockets_file_may_connect_and_no_other() {
    if std::env::var_os("GITHUB_ACTIONS").is_none() || std::env::var_os(ASKED).is_none() {
        eprintln!("only on GitHub's machines, and where {ASKED} is set");
        return;
    }
    let world = super::World::new(super::PLAIN);
    let runs = world.platform.folders().make(Folder::Runtime).unwrap();
    let name = format!("ot-rights-{}", std::process::id());
    let public = PathBuf::from(std::env::var_os("ProgramData").unwrap()).join(&name);
    std::fs::create_dir(&public).unwrap();
    let _leaves = Leaves(public.clone(), name.clone());
    let mine = public.join("mine");
    std::fs::create_dir(&mine).unwrap();
    let user = format!("{}:(OI)(CI)(F)", run("whoami", &[]).trim());
    icacls(&mine, &["/inheritance:r", "/grant", &user]);

    // Each with who gets in: this user without the administrator's part, another one.
    let all = [
        // Where a proxy's is, with the rights the folder hands down.
        (runs.join("r.sock"), None, "open", "refused"),
        (mine.join("m.sock"), None, "open", "refused"),
        (public.join("read.sock"), Some(everybody("(R)")), "refused", "refused"),
        (public.join("write.sock"), Some(everybody("(W)")), "open", "open"),
        // So the folder protects nothing that its file gives away.
        (mine.join("write.sock"), Some(everybody("(W)")), "open", "open"),
    ];
    let mut listening = Vec::new();
    for (path, rights, ..) in &all {
        listening.push(listens(path));
        if let Some(rights) = rights {
            icacls(path, &["/inheritance:r", "/grant", rights]);
        }
    }
    let list: String = all.iter().map(|(path, ..)| format!("{}\n", path.display())).collect();

    let same = somebody_else(&public.join("same"), &list, |line| {
        run("runas", &["/trustlevel:0x20000", line]);
    });
    let other = somebody_else(&public.join("other"), &list, |line| {
        let once = ["/sc", "once", "/st", "23:59", "/tr", line];
        run(
            "schtasks",
            &[&["/create", "/f", "/tn", &name, "/ru", LOCAL_SERVICE], &once[..]].concat(),
        );
        run("schtasks", &["/run", "/tn", &name]);
    });
    let own = tries(&list);
    for (at, (path, _, expected, others)) in all.iter().enumerate() {
        let said = |all: &str| all.lines().nth(at).unwrap_or_default().to_owned();
        let path = path.display();
        assert_eq!(said(&other), *others, "another user at {path}");
        assert_eq!(said(&same), *expected, "this user, no administrator, at {path}");
        assert_eq!(said(&own), "open", "an administrator at {path}");
    }
}

/// What a list of rights gives, as `icacls` saves it: `D:PAI(A;OICI;FA;;;SY)…`.
fn list(path: &Path) -> String {
    let file = tempfile::NamedTempFile::new().unwrap();
    icacls(path, &["/save", file.path().to_str().unwrap()]);
    // UTF-16, of which all that matters here is ASCII.
    let saved = std::fs::read(file.path()).unwrap().into_iter().filter(|it| *it != 0);
    let saved: String = saved.map(char::from).collect();
    let at = saved.find("D:").unwrap_or_else(|| panic!("no list of {}: {saved}", path.display()));
    saved[at..].trim().to_owned()
}

/// Each entry's kind, flags, rights and whom it is about.
fn entries(list: &str) -> Vec<[String; 4]> {
    let all = list.split('(').skip(1).map(|it| it.split(')').next().unwrap());
    all.map(|it| {
        let parts: Vec<_> = it.split(';').collect();
        [parts[0], parts[1], parts[2], parts[5]].map(ToOwned::to_owned)
    })
    .collect()
}

/// The list itself, entry by entry: the person, the system and its administrators, and
/// nobody else, on the folder and on what somebody who knows nothing of it makes there.
#[test]
fn the_folder_and_a_socket_in_it_have_three_on_their_list_and_no_more() {
    let world = super::World::new(super::PLAIN);
    let folder = world.platform.folders().make(Folder::Runtime).unwrap();
    let path = super::super::socket(&folder);
    let _listens = listens(&path);
    let (of_folder, of_socket) = (list(&folder), list(&path));
    println!("the folder: {of_folder}\nthe socket: {of_socket}");
    let flags = of_folder.split('(').next().unwrap();
    assert!(flags.contains('P'), "it takes over what stands above it: {of_folder}");
    let mut whom = Vec::new();
    for [kind, flags, rights, who] in entries(&of_folder) {
        assert_eq!((&*kind, &*flags, &*rights), ("A", "OICI", "FA"), "{of_folder}");
        whom.push(who);
    }
    whom.sort();
    assert!(whom.len() == 3 && ["SY", "BA"].iter().all(|it| whom.iter().any(|who| who == it)));
    let mut theirs = Vec::new();
    for [kind, flags, rights, who] in entries(&of_socket) {
        // One Windows says of such a socket that these came from its folder, another copies
        // them without a word of it.
        assert!(matches!(&*flags, "ID" | ""), "{of_socket}");
        assert_eq!((&*kind, &*rights), ("A", "FA"), "{of_socket}");
        theirs.push(who);
    }
    theirs.sort();
    assert_eq!(theirs, whom, "{of_socket}");
    // The third is this person, by what the system says of the owner too.
    assert!(is_ours_alone(&folder).unwrap() && is_ours_alone(&path).unwrap());

    // To read it is no way to connect, but it isn't ours alone any more.
    icacls(&path, &["/grant", &everybody("(R)")]);
    assert!(!is_ours_alone(&path).unwrap());
}

/// A person whose name isn't in English: `kubectl` and we say the same path in UTF-8.
#[test]
fn a_socket_is_found_under_a_name_that_isnt_ascii() {
    let world = super::World::new(super::PLAIN);
    let folder = world.home.join("Çağrı Öz");
    std::fs::create_dir(&folder).unwrap();
    let path = folder.join("k.sock");
    let _listens = listens(&path);
    assert!(std::fs::symlink_metadata(&path).is_ok(), "{:?}", std::fs::read_dir(&folder));
    assert_eq!(tries(&format!("{}\n", path.display())), "open\n");
}
