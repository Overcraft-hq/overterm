//! What a terminal that is pinned to a context is opened with.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

use overterm_kube::pin;
use overterm_kube::settings::ContextSettings;
use overterm_kube::{Contexts, Kubeconfigs};
use overterm_platform::process::ProcessId;
use overterm_platform::{App, Folder, Platform};

const CONFIG: &str = "\
current-context: acme-dev
contexts:
- {name: acme-dev, context: {cluster: dev, user: nobody}}
- {name: 'it''s \"shop\"', context: {cluster: shop, user: 'a: b', namespace: payments}}
clusters:
- {name: shop, cluster: {server: 'https://shop.acme.example'}}
users:
- {name: 'a: b', user: {token: hunter22}}
";
const SHOP: &str = "it's \"shop\"";

fn read(
    platform: &Platform,
    files: &str,
    settings: &BTreeMap<String, ContextSettings>,
) -> Contexts {
    let environment = platform.environment().without("KUBECONFIG").with("KUBECONFIG", files);
    let reading = Kubeconfigs::of(platform, &environment, &[]).read(settings, SystemTime::now());
    assert_eq!(reading.unread, []);
    reading.contexts
}

fn run() -> (Platform, PathBuf, String) {
    let platform = Platform::isolated(App::OVERTERM).unwrap();
    let home = platform.folders().make(Folder::Home).unwrap();
    let file = home.join("config");
    fs::write(&file, CONFIG).unwrap();
    let folder = platform.folders().path(Folder::Support).join("Kubernetes/Contexts");
    (platform, folder, file.to_str().unwrap().to_owned())
}

#[test]
fn a_plain_kubectl_goes_to_the_context_and_the_files_stay_as_they_are() {
    let (platform, folder, file) = run();
    let contexts = read(&platform, &file, &BTreeMap::new());
    let pinned = pin::write(&platform, contexts.get(SHOP).unwrap(), Some("tools")).unwrap();
    let value = pinned.kubeconfig.to_str().unwrap();
    let files: Vec<_> = std::env::split_paths(value).collect();
    assert_eq!(files.len(), 2);
    assert!(files[0].starts_with(&folder) && files[1].to_str() == Some(&file));
    let own = fs::read_to_string(&files[0]).unwrap();
    assert!(!own.contains("hunter22") && !own.contains("acme.example"), "{own}");
    // Read as `kubectl` reads them: the first that says it counts.
    // A test's own files are in its home, and nowhere else.
    let there = platform.folders().path(Folder::Home).join("pin");
    fs::write(&there, &own).unwrap();
    let both = std::env::join_paths([&there, &files[1]]).unwrap();
    let both = read(&platform, both.to_str().unwrap(), &BTreeMap::new());
    let current = both.current().unwrap();
    assert_eq!((&*current.name, current.opens_in()), (SHOP, Some("tools")));
    assert_eq!(current.cluster, "shop");
    assert_eq!(fs::read_to_string(&file).unwrap(), CONFIG);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(fs::metadata(&files[0]).unwrap().permissions().mode() & 0o777, 0o600);
    }
}

#[test]
fn each_terminal_has_its_own_file_and_those_of_apps_that_are_gone_go() {
    let (platform, folder, file) = run();
    let contexts = read(&platform, &file, &BTreeMap::new());
    let context = contexts.get("acme-dev").unwrap();
    pin::write(&platform, context, None).unwrap();
    // The process of this one can't be: nothing else has its number and this start.
    let own = ProcessId::current().to_string();
    let (pid, rest) = own.split_once('.').unwrap();
    let (start, boot) = rest.split_once('.').unwrap();
    let gone = format!("{pid}.{}.{boot}", start.parse::<u64>().unwrap() + 1);
    assert!(gone.parse::<ProcessId>().is_ok(), "{gone}");
    fs::write(folder.join(format!("{gone}-0.yaml")), "").unwrap();
    fs::write(folder.join("notes.yaml"), "").unwrap();
    pin::write(&platform, context, None).unwrap();
    let mut left: Vec<_> = fs::read_dir(&folder)
        .unwrap()
        .map(|it| it.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    assert_eq!(left.len(), 3, "{left:?}");
    assert!(left.contains(&"notes.yaml".to_owned()));
    assert!(left.iter().filter(|it| it.starts_with(&own)).count() == 2, "{left:?}");
}

#[test]
fn it_opens_where_the_person_wants_it_if_that_is_there() {
    let (platform, _, file) = run();
    let home = platform.folders().path(Folder::Home).to_owned();
    let folder = |name: &str| {
        let settings =
            ContextSettings { terminal_directory: Some(name.into()), ..Default::default() };
        let contexts = read(&platform, &file, &[("acme-dev".to_owned(), settings)].into());
        pin::write(&platform, contexts.get("acme-dev").unwrap(), None).unwrap().folder
    };
    assert_eq!(folder("~/infra"), None);
    fs::create_dir(home.join("infra")).unwrap();
    assert_eq!(folder("~/infra"), Some(home.join("infra")));
    assert_eq!(folder("infra"), None, "an app stands in no folder");
}
