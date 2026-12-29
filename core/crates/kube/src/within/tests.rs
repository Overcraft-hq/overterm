use serde_json::json;

use super::writes::fits;
use super::*;

#[test]
fn a_listing_is_read_by_whole_names() {
    let answer =
        b"f\t12\tb.txt\0d\t-\tsrc\0l\t-\tlatest\0f\t-\ta\nname\0f\t1\tevil\xe2\x80\xaetxt.exe\0\
                   f\t1\tnot\xffutf\0o\t-\tpipe\0x\t1\tno kind\0f\t1\t..\0f\t1\ta/b\0f\t9\thalf";
    let listing = Listing::read(answer, true);
    let all: Vec<_> = listing.entries.iter().map(|it| (&*it.shown, it.is, it.size)).collect();
    let wanted = [
        ("src", Is::Folder, None),
        ("a\\u{a}name", Is::File, None),
        ("b.txt", Is::File, Some(12)),
        ("evil\\u{202e}txt.exe", Is::File, Some(1)),
        ("latest", Is::Link, None),
        ("not\u{FFFD}utf", Is::File, Some(1)),
        ("pipe", Is::Other, None),
    ];
    assert_eq!(all, wanted);
    assert!(!listing.is_cut);
    let told = listing.entries.iter().filter(|it| it.can_be_told).map(|it| &*it.name);
    assert_eq!(told.collect::<Vec<_>>(), ["src", "b.txt", "latest", "pipe"]);
    assert!(Listing::read(b"f\t1\ta\0more\0", true).is_cut);
    assert!(Listing::read(b"", true).entries.is_empty());
}

#[test]
fn a_path_has_no_way_back_in_it() {
    let of = |typed: &str| path(typed, "/var/log");
    assert_eq!(of("app").as_deref(), Some("/var/log/app"));
    assert_eq!(of("../../../etc//./nginx/").as_deref(), Some("/etc/nginx"));
    assert_eq!(of("/..").as_deref(), Some("/"));
    assert_eq!((of(" "), of("a\nb"), of("a\u{202E}b")), (None, None, None));
    assert_eq!(
        (above("/etc/nginx"), above("/etc"), above("/")),
        ("/etc".into(), "/".into(), "/".into())
    );
    assert_eq!((join("/", "a"), join("/b", "a"), name("/b/a")), ("/a".into(), "/b/a".into(), "a"));
}

#[test]
fn a_name_here_is_only_a_name() {
    for it in ["", ".", "..", "a/b", "a\\b", "a\u{7}", "a\u{202E}b", "a\u{FFFD}", &"a".repeat(256)]
    {
        assert!(!fits(it, false) && !fits(it, true), "{it:?}");
    }
    for it in ["CON", "nul.txt", "com1", "LPT\u{b9}.log", "a:b", "a.", "a ", "a?", "aux .c"] {
        assert!(fits(it, false) && !fits(it, true), "{it:?}");
    }
    for it in ["app.log", ".env", "conf.d", "com10", "çay", "console"] {
        assert!(fits(it, false) && fits(it, true), "{it:?}");
    }
}

#[test]
fn a_container_says_where_it_begins_and_what_is_held() {
    let pod = json!({"spec": {
        "volumes": [
            {"name": "keys", "secret": {}}, {"name": "conf", "configMap": {}},
            {"name": "token", "projected": {}}, {"name": "data", "emptyDir": {}},
        ],
        "containers": [
            {"name": "web", "workingDir": "/srv/app/", "volumeMounts": [
                {"name": "keys", "mountPath": "/etc/keys/"}, {"name": "data", "mountPath": "/data"},
                {"name": "token", "mountPath": "/var/run/secrets/kubernetes.io/serviceaccount"},
                {"name": "nobody knows", "mountPath": "/what"},
            ]},
            {"name": "proxy"},
        ],
    }});
    let homes = homes(&pod, &["web".into(), "proxy".into()]);
    assert_eq!(homes[0].folder, "/srv/app");
    let wanted = ["/etc/keys", "/var/run/secrets/kubernetes.io/serviceaccount", "/what"];
    assert_eq!(homes[0].held, wanted);
    let proxy = Home { container: "proxy".into(), folder: "/".into(), held: Vec::new() };
    assert_eq!(homes[1], proxy);
}

#[test]
fn what_kubectl_is_told_names_the_pod_and_the_container() {
    let at = (Some("shop"), "cart-0", "web");
    let exec = exec(at, "true", &["/etc"], Some(b"x".to_vec()), LISTS_WITHIN);
    let words =
        "exec --stdin --namespace=shop --container=web pod/cart-0 -- sh -c true overterm /etc";
    assert_eq!(exec.words.join(" "), words);
}

#[test]
fn an_image_without_a_shell_is_said() {
    let said = "error: Internal error occurred: exec: \"sh\": executable file not found in $PATH";
    let ended = Ended { code: 126, said: said.into() };
    assert!(why(&ended, "/").unwrap().starts_with("This image has no shell"));
    assert_eq!(why(&Ended::default(), "/"), None);
    let ended = Ended { code: 1, said: "a\u{202E}b".into() };
    assert_eq!(why(&ended, "/").unwrap(), "a\\u{202e}b");
}

mod folder {
    //! What a hostile container could send.

    use std::fs;
    use std::path::Path;

    use overterm_docker::tar;

    use super::super::*;

    fn entry(name: &str, kind: u8, link: &str, data: &[u8]) -> Vec<u8> {
        let size = data.len() as i64;
        let mut all = tar::header(name, size, 0o777, 0, kind, 0, 0, link).unwrap();
        all.extend_from_slice(data);
        all.resize(all.len() + tar::padding(data.len()), 0);
        all
    }

    fn unpacks(at: &Path, entries: &[Vec<u8>]) -> Result<Copied, String> {
        let to = To { path: at.join("out"), replaces: false };
        let mut folder = Folder::new(to)?;
        let mut all = entries.concat();
        all.resize(all.len() + 2 * tar::BLOCK, 0);
        for piece in all.chunks(700) {
            if !folder.hears(piece) {
                break;
            }
        }
        folder.ends()
    }

    fn names(at: &Path) -> Vec<String> {
        let mut all: Vec<_> = fs::read_dir(at)
            .unwrap()
            .map(|it| it.unwrap().file_name().into_string().unwrap())
            .collect();
        all.sort();
        all
    }

    #[test]
    fn nothing_leaves_the_folder_that_was_chosen() {
        let outer = tempfile::tempdir().unwrap();
        let at = outer.path().join("here");
        fs::create_dir(&at).unwrap();
        fs::write(outer.path().join("mine"), "mine").unwrap();
        let copied = unpacks(
            &at,
            &[
                entry("./", b'5', "", b""),
                entry("./a/", b'5', "", b""),
                entry("./a/kept", b'0', "", b"kept"),
                // Out of it: by its name, by a link and what stands behind one, by a hard link.
                entry("../mine", b'0', "", b"theirs"),
                entry("./a/../../../mine", b'0', "", b"theirs"),
                entry("/etc/theirs", b'0', "", b"theirs"),
                entry("./up", b'2', "../..", b""),
                entry("./up/mine", b'0', "", b"beside"),
                entry("./hard", b'1', "../mine", b""),
                entry("./pipe", b'6', "", b""),
                entry("./a/kept", b'0', "", b"again"),
                entry("./a/kept/", b'5', "", b""),
                entry("./evil\u{202E}txt", b'0', "", b"x"),
            ],
        );
        let copied = copied.unwrap();
        assert_eq!((copied.files, copied.left_out), (2, 9));
        assert_eq!(copied.named[0], "../mine");
        assert_eq!(fs::read_to_string(outer.path().join("mine")).unwrap(), "mine");
        assert_eq!(names(outer.path()), ["here", "mine"]);
        assert_eq!(names(&at), ["out"]);
        let out = at.join("out");
        assert_eq!(names(&out), ["a", "up"]);
        assert_eq!(fs::read_to_string(out.join("a/kept")).unwrap(), "kept");
        // No link was made, so what came behind it is in a folder of its own.
        assert!(fs::symlink_metadata(out.join("up")).unwrap().is_dir());
    }

    #[test]
    fn what_is_there_already_stays() {
        let at = tempfile::tempdir().unwrap();
        fs::create_dir(at.path().join("out")).unwrap();
        let why = unpacks(at.path(), &[]).unwrap_err();
        assert!(why.ends_with("already, and it was left as it is."), "{why}");
        assert_eq!(names(at.path()), ["out"]);

        let to = |replaces| To { path: at.path().join("file"), replaces };
        let copies = |to: To, text: &str| {
            let mut file = OneFile::new(to)?;
            file.hears(text.as_bytes());
            file.ends()
        };
        assert_eq!(copies(to(false), "3\none").unwrap().bytes, 3);
        assert!(copies(to(false), "3\ntwo").is_err());
        assert_eq!(fs::read_to_string(at.path().join("file")).unwrap(), "one");
        assert!(copies(to(true), "5\ntwo").unwrap_err().contains("cut short"));
        assert!(copies(to(true), "what\ntwo").is_err());
        assert_eq!(fs::read_to_string(at.path().join("file")).unwrap(), "one");
        // One that grew while it was read is had as it came.
        assert_eq!(copies(to(true), "3\nthree").unwrap().bytes, 5);
        assert_eq!(names(at.path()), ["file", "out"], "nothing half done is left");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_that_is_there_is_replaced_and_not_followed() {
        let at = tempfile::tempdir().unwrap();
        let (mine, link) = (at.path().join("mine"), at.path().join("link"));
        fs::write(&mine, "mine").unwrap();
        std::os::unix::fs::symlink(&mine, &link).unwrap();
        let mut file = OneFile::new(To { path: link.clone(), replaces: true }).unwrap();
        file.hears(b"6\ntheirs");
        file.ends().unwrap();
        assert_eq!(fs::read_to_string(&mine).unwrap(), "mine");
        assert_eq!(fs::read_to_string(&link).unwrap(), "theirs");
    }

    #[test]
    fn it_has_an_end() {
        let at = tempfile::tempdir().unwrap();
        let mut long = tar::header("a", MOST_OUT as i64 + 1, 0o644, 0, b'0', 0, 0, "").unwrap();
        long.resize(tar::BLOCK * 4, 0);
        assert!(unpacks(at.path(), &[long]).unwrap_err().contains("512 MB"));
        let many = (0..=MOST_COPIED).map(|it| entry(&format!("{it}/"), b'5', "", b""));
        let many: Vec<_> = many.collect();
        assert!(unpacks(at.path(), &many).unwrap_err().contains("20000"));
        assert!(names(at.path()).is_empty());
        let to = To { path: at.path().join("out"), replaces: false };
        let mut cut = Folder::new(to).unwrap();
        cut.hears(&entry("a", b'0', "", b"some")[..600]);
        assert!(cut.ends().unwrap_err().contains("cut short"));
        assert!(names(at.path()).is_empty());
    }
}
