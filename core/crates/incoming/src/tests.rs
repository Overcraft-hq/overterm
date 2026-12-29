use super::*;

const ID: &str = "6F9619FF-8B86-D011-B42D-00C04FC964FF";

fn link(text: &str) -> Option<Asked> {
    read_on(text, false).ok()
}

fn problem(text: &str) -> Option<Problem> {
    read_on(text, false).err()
}

fn of(name: &str) -> Option<Problem> {
    Some(Problem::Parameter(name.into()))
}

fn tab(id: Option<&str>, name: Option<&str>) -> Option<Asked> {
    let (id, name) = (id.map(str::to_owned), name.map(str::to_owned));
    Some(Asked::For(Link::Tab { id, name }))
}

#[test]
fn each_kind_is_read() {
    assert_eq!(link(&format!("overterm://tab?id={ID}")), tab(Some(ID), None));
    assert_eq!(link("overterm://tab?name=my%20api"), tab(None, Some("my api")));
    let whole = format!("OVERTERM://Tab/?name=a&id={ID}");
    assert_eq!(link(&whole), tab(Some(ID), Some("a")));
    let folder = |it: &str| Some(Asked::For(Link::Folder(it.into())));
    assert_eq!(link("overterm://open?path=/home/me/my%20app/"), folder("/home/me/my app"));
    assert_eq!(link("overterm://open?path=%2Fhome%2Fgit%C3%BC"), folder("/home/gitü"));
    for all in ["overterm://settings", "overterm://settings/"] {
        assert_eq!(link(all), Some(Asked::For(Link::Setting(None))));
    }
    let key = "appearance.paneHeaders";
    let setting = Asked::For(Link::Setting(Some(key.into())));
    assert_eq!(link(&format!("overterm://settings/{key}")), Some(setting));
    let review = Link::Review { repository: "acme/shop.js".into(), number: 12 };
    let review = Some(Asked::For(review));
    assert_eq!(link("overterm://review?repo=acme/shop.js&number=12"), review);
    assert_eq!(link("overterm://review?repo=acme%2Fshop.js&number=12"), review);
    assert_eq!(link("overterm://new-task"), Some(Asked::NewTask));
    assert_eq!(link("overterm://attention/"), Some(Asked::Attention));
}

#[test]
fn what_is_none_of_ours() {
    let long = format!("overterm://tab?name={}", "a".repeat(LONGEST));
    for text in [
        "",
        "overterm",
        "overterm:",
        "overterm://",
        "overterm:///open?path=/a",
        "https://tab?name=a",
        "overterm:tab?name=a",
        "overterm://me@tab?name=a",
        "overterm://me:pw@tab?name=a",
        "overterm://tab:80?name=a",
        "overterm://tab?name=a#x",
        "overterm://tab/more?name=a",
        "overterm://open/x?path=/a",
        "overterm://tab?name=a b",
        "overterm://tab?name=a\n",
        "overterm://tab?name=ü",
        "overterm://settings?key=general.theme",
        "überterm://tab?name=a",
        "overterm://new-task?prompt=ls",
        "overterm://new-task/x",
        "overterm://attention?tab=1",
        "overterm://tab?name=%2",
        long.as_str(),
    ] {
        assert_eq!(problem(text), Some(Problem::Malformed), "{text}");
    }
    for text in ["overterm://run?command=ls", "overterm://type?text=a", "overterm://setting/x"] {
        assert_eq!(problem(text), Some(Problem::Unknown), "{text}");
    }
}

/// Nothing goes by unread.
#[test]
fn each_parameter_is_known_and_there_once() {
    for text in [
        "overterm://open?path=/a&command=ls",
        "overterm://open?path=/a&path=/b",
        "overterm://tab?name=a&run=1",
        "overterm://review?repo=a/b&number=1&number=2",
        "overterm://open?Path=/a",
        "overterm://open?path=/a&",
    ] {
        assert_eq!(problem(text), Some(Problem::Malformed), "{text}");
    }
    for (text, name) in [
        ("overterm://open", "path"),
        ("overterm://open?", "path"),
        ("overterm://open?path", "path"),
        ("overterm://open?path=", "path"),
        ("overterm://tab", "name"),
        ("overterm://tab?id=1%202", "id"),
        ("overterm://tab?id=12-3&name=a", "id"),
        ("overterm://review?repo=a/b", "number"),
    ] {
        assert_eq!(problem(text), of(name), "{text}");
    }
}

#[test]
fn a_folder_is_whole_plain_and_of_this_computer() {
    let long = format!("/{}", "a".repeat(1100));
    for path in [
        "src/app",
        "~/src",
        "/",
        "//",
        "/a//b",
        "/a/../b",
        "/a/./b",
        "/..",
        "/a/..",
        "/a/%2E%2E/b",
        "/net/host/share",
        "/Network/Servers",
        "/NET/x",
        "file:///a",
        "C:/work",
        long.as_str(),
    ] {
        let text = format!("overterm://open?path={path}");
        assert_eq!(problem(&text), of("path"), "{path}");
    }
}

#[test]
fn a_folder_of_windows() {
    let read = |path: &str| read_on(&format!("overterm://open?path={path}"), true);
    let folder = |it: &str| Ok(Asked::For(Link::Folder(it.into())));
    assert_eq!(read("C:%5Cwork%5Cmy%20shop%5C"), folder("C:\\work\\my shop"));
    assert_eq!(read("d:/work"), folder("d:/work"));
    // Another computer is told who looks there, as soon as somebody does.
    for path in [
        "%5C%5Chost%5Cshare",
        "//host/share",
        "%5C%5C?%5CC:%5Cwork",
        "%5C%5C.%5Cpipe%5Cx",
        "C:work",
        "C:%5C",
        "C:%5Ca%5C..%5Cb",
        "C:%5Ca:stream",
        "C:%5Ca.%5Cb",
        "/work",
        "CC:/work",
        "%C3%BC:/a",
        "/%5Chost%5Cshare",
        "C:/a%E2%80%AEb",
    ] {
        assert_eq!(read(path).err(), of("path"), "{path}");
    }
    // The others are read as they are elsewhere.
    assert_eq!(read_on("overterm://attention", true), Ok(Asked::Attention));
    let twice = "overterm://open?path=C:/a&path=C:/b";
    assert_eq!(read_on(twice, true), Err(Problem::Malformed));
}

/// What a question shows is what is there.
#[test]
fn text_that_hides_or_turns_is_refused() {
    for hidden in [
        "%00",
        "%0A",
        "%0D",
        "%09",
        "%1B",
        "%7F",
        "%E2%80%AE",
        "%E2%80%8B",
        "%E2%80%A8",
        "%E2%81%A6",
        "%EF%BB%BF",
        "%C2%AD",
        "%EE%80%80",
        "%FF",
    ] {
        let read = |kind: &str| problem(&format!("overterm://{kind}a{hidden}b"));
        assert_eq!(read("open?path=/"), of("path"), "{hidden}");
        assert_eq!(read("tab?name="), of("name"), "{hidden}");
    }
    assert_eq!(problem("overterm://tab?name=%20%20"), of("name"));
}

#[test]
fn a_repository_and_a_number_are_githubs() {
    let long = format!("{}/b", "a".repeat(40));
    for repo in [
        "shop",
        "a/b/c",
        "/b",
        "a/",
        "-a/b",
        "a/..",
        "a/.",
        "a_b/c",
        "a%20b/c",
        "a/b%3Bls",
        "a/$(x)",
        long.as_str(),
    ] {
        let text = format!("overterm://review?repo={repo}&number=1");
        assert_eq!(problem(&text), of("repo"), "{repo}");
    }
    for number in ["0", "-1", "+1", "1.5", "0x1", "1e3", "abc", "9999999999", "%D9%A1"] {
        let text = format!("overterm://review?repo=a/b&number={number}");
        assert_eq!(problem(&text), of("number"), "{number}");
    }
}

#[test]
fn a_settings_name_is_a_word() {
    let long = "a".repeat(90);
    for key in ["a/b", "a%20b", "../x", "a;b", long.as_str()] {
        let text = format!("overterm://settings/{key}");
        assert_eq!(problem(&text), of("setting"), "{key}");
    }
}

#[test]
fn a_tabs_link_reads_back() {
    for scheme in SCHEMES {
        for name in ["api", "a & b = c?", "ünïcode #1", "50% +1"] {
            let written = to_tab(scheme, ID, name);
            assert!(written.starts_with(&format!("{scheme}://tab?id=")), "{written}");
            assert_eq!(link(&written), tab(Some(ID), Some(name)), "{name}");
        }
        assert_eq!(link(&to_tab(scheme, ID, "a\u{202E}b")), tab(Some(ID), None));
    }
}

#[test]
fn a_previews_scheme_is_read_by_the_same_rules() {
    for scheme in ["overterm-preview", "OVERTERM-Preview", "overterm"] {
        let read = |rest: &str| read_on(&format!("{scheme}:{rest}"), false);
        assert!(is_one(&format!("{scheme}:")));
        assert_eq!(read("//new-task"), Ok(Asked::NewTask));
        assert_eq!(read("//attention"), Ok(Asked::Attention));
        assert_eq!(read("//open?path=/a"), Ok(Asked::For(Link::Folder("/a".into()))));
        assert_eq!(read("//open?path=/a&run=ls"), Err(Problem::Malformed));
        assert_eq!(read("//run?command=ls"), Err(Problem::Unknown));
        assert_eq!(read("tab?name=a"), Err(Problem::Malformed));
        // As long as it came, not as it is read.
        let begins = format!("{scheme}://tab?name=");
        let fits = format!("{begins}{}", "a".repeat(LONGEST - begins.len()));
        assert!(read_on(&fits, false).is_ok());
        assert_eq!(read_on(&format!("{fits}a"), false), Err(Problem::Malformed));
    }
    for other in ["overterm-dev://new-task", "overtermx://new-task", "x-overterm-preview://a"] {
        assert!(!is_one(other), "{other}");
        assert_eq!(problem(other), Some(Problem::Malformed), "{other}");
    }
    for file in ["overterm", "/a/overterm:b", "C:\\overterm", ""] {
        assert!(!is_one(file), "{file}");
    }
}
