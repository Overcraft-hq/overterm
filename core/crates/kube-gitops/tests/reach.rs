//! Whether what is checked out has got to the cluster, by a throwaway checkout's own git,
//! which has nobody's configuration and never fetches.

mod common;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::{application, flux, ready, with};
use overterm_kube_gitops::checkout::{Checkout, Remote, Why, found};
use overterm_kube_gitops::deployed::{self, Tagged};
use overterm_kube_gitops::git::Commit;
use overterm_kube_gitops::ladder::Peers;
use overterm_kube_gitops::lands::Far;
use overterm_kube_gitops::object::{Object, Role};
use overterm_kube_gitops::reach::{Answer, FILES, Question, Stands, answer};
use overterm_kube_gitops::repository::Repository;
use serde_json::{Value, json};
use tempfile::TempDir;

const SHOP: &str = "https://git.acme.example/acme/shop.git";
/// Nobody's here.
const ELSEWHERE: &str = "0123456789abcdef0123456789abcdef01234567";

struct Shop {
    _folder: TempDir,
    root: PathBuf,
    asked: RefCell<Vec<String>>,
}

impl Shop {
    /// `main` has `first` and `second`, as the remote had it when it was last asked, and what
    /// is checked out parted from the first with a commit of its own.
    fn new() -> (Self, [String; 3]) {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("shop");
        fs::create_dir(&root).unwrap();
        fs::write(root.with_file_name("gitconfig"), "").unwrap();
        let shop = Self { _folder: folder, root, asked: RefCell::default() };
        shop.git(&["init", "-q", "-b", "main"]);
        shop.write("apps/web/web.yaml", "one");
        shop.write("notes", "one");
        let first = shop.commit("first");
        shop.write("apps/web/web.yaml", "two");
        let second = shop.commit("second");
        shop.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        shop.git(&["switch", "-q", "-c", "fix/orders", &first]);
        shop.write("apps/web/more.yaml", "own");
        let own = shop.commit("own");
        (shop, [first, second, own])
    }

    fn run(&self, words: &[&str]) -> Result<String, String> {
        let done = Command::new("git")
            .args(["-c", "user.name=Acme", "-c", "user.email=dev@acme.example"])
            .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
            .args(words)
            .current_dir(&self.root)
            .env("GIT_CONFIG_GLOBAL", self.root.with_file_name("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("LC_ALL", "C")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .output()
            .expect("git");
        let text = |bytes| String::from_utf8(bytes).unwrap();
        if done.status.success() { Ok(text(done.stdout)) } else { Err(text(done.stderr)) }
    }

    fn git(&self, words: &[&str]) -> String {
        self.run(words).unwrap_or_else(|why| panic!("{words:?}: {why}")).trim().into()
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn commit(&self, message: &str) -> String {
        self.git(&["add", "."]);
        self.git(&["commit", "-qm", message]);
        self.git(&["rev-parse", "HEAD"])
    }

    fn checkout(&self) -> Checkout {
        let remote = Remote {
            name: "origin".into(),
            repository: Repository::of(SHOP).unwrap(),
            default_branch: Some("main".into()),
        };
        Checkout { root: self.root.clone(), remotes: vec![remote], branch: None }
    }

    /// Of the first of `objects` that is from here.
    #[track_caller]
    fn question(&self, objects: &[Object]) -> Question {
        let (checkout, peers) = (self.checkout(), Peers::of(objects));
        let found = found(&checkout, &[], &[], &peers, "kind-fake");
        let [one] = &found[..] else { panic!("{found:?}") };
        let object = peers.get(&one.key).unwrap();
        Question::of(object, &one.whys[0], &checkout, &peers, Some("Ready")).unwrap()
    }

    fn stands(&self) -> Stands {
        Stands::read(&|words| self.ask(words)).unwrap()
    }

    fn ask(&self, words: Vec<String>) -> Result<String, String> {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        self.asked.borrow_mut().push(words.join(" "));
        self.run(&words)
    }

    #[track_caller]
    fn answer(&self, objects: &[Object]) -> Answer {
        let question = self.question(objects);
        answer(&question.asks, &self.stands(), &self.root, &|words| self.ask(words))
    }
}

/// An Application of `apps/web` that has synced `applied` where git had `wanted`.
fn web(applied: &str, wanted: &str) -> Value {
    let source = json!({ "repoURL": SHOP, "path": "apps/web", "targetRevision": "HEAD" });
    let done = json!([{ "id": 1, "revision": applied, "source": source,
        "deployedAt": common::ago(60) }]);
    application(
        "acme-web",
        json!({ "source": source, "destination": { "namespace": "shop" } }),
        json!({ "sync": { "status": "Synced", "revision": wanted }, "history": done }),
    )
}

fn kustomization(applied: &str, attempted: &str, ready: Value) -> Object {
    let spec = json!({ "path": "./apps/web", "interval": "5m",
        "sourceRef": { "kind": "GitRepository", "name": "acme" } });
    common::read(&flux(
        Role::Kustomization,
        "acme-web",
        spec,
        json!({ "lastAppliedRevision": applied, "lastAttemptedRevision": attempted,
            "conditions": [ready] }),
    ))
}

fn repository(fetched: &str) -> Object {
    common::read(&common::object(
        common::SOURCE,
        "GitRepository",
        "flux-system",
        "acme",
        json!({ "spec": { "url": SHOP, "ref": { "branch": "main" } },
            "status": { "artifact": { "revision": fetched, "lastUpdateTime": common::ago(5) } } }),
    ))
}

#[test]
fn what_argo_cd_synced_is_held_against_both_branches() {
    let (shop, [first, second, _]) = Shop::new();
    let said = shop.answer(&[common::read(&web(&first, &first))]);
    let short = &first[..7];
    assert_eq!(
        said.manifests,
        format!("manifests at {short}, 1 commit behind origin/main; this branch is 1 commit ahead")
    );
    assert_eq!(said.differs_from.map(|it| it.to_string()), Some(first.clone()));
    assert_eq!(
        said.since.unwrap(),
        format!("1 commit under apps/web on origin/main since {short}, not synced")
    );
    let changed = said.changed.unwrap();
    assert_eq!(changed.files, ["apps/web/more.yaml"]);
    assert_eq!(changed.to_string(), "1 file under apps/web on this branch");
    assert_eq!((&*changed.against, changed.base.to_string()), ("origin/main", first.clone()));
    assert!(said.besides.is_empty() && said.fetched.is_none() && said.is_of_last_fetch);

    let said = shop.answer(&[common::read(&web(&second, &second))]);
    let short = &second[..7];
    assert_eq!(
        said.manifests,
        format!(
            "manifests at {short}, up to date with origin/main; this branch is 1 commit ahead; \
             it has 1 commit this branch doesn't"
        )
    );
    assert_eq!(
        said.since.unwrap(),
        format!("no change under apps/web since {short} on origin/main")
    );

    // What git has, and which is newer.
    let said = shop.answer(&[common::read(&web(&first, &second))]);
    let (old, new) = (&first[..7], &second[..7]);
    assert_eq!(
        said.fetched.unwrap(),
        format!("git has {new}; Argo CD synced {old} (newer than {old})")
    );
}

#[test]
fn what_flux_only_tried_isnt_applied() {
    let (shop, [first, second, own]) = Shop::new();
    let failed = ready("False", "BuildFailed", "no such file", 60);
    let main = |commit: &str| format!("main@sha1:{commit}");
    let objects =
        [kustomization(&main(&first), &main(&own), failed.clone()), repository(&main(&second))];
    let question = shop.question(&objects);
    let (old, tried) = (&first[..7], &own[..7]);
    assert_eq!(
        question.attempted(&shop.stands()).unwrap(),
        format!(
            "Flux tried {tried} (this branch's HEAD) and failed: BuildFailed: no such file; \
             {old} is still applied"
        )
    );
    assert_eq!(question.source(), "from Flux's applied revision (Kustomization acme-web, Ready)");
    let said = shop.answer(&objects);
    assert!(said.manifests.starts_with(&format!("manifests at {old}, 1 commit behind")));
    // That is Argo CD's: Flux applies all of a revision.
    assert_eq!(said.since, None);
    let new = &second[..7];
    assert_eq!(
        said.fetched.unwrap(),
        format!("Flux fetched main@{new}, not applied yet (newer than main@{old})")
    );
    // The two have a line of their own each.
    let apart = [
        kustomization(&main(&second), &main(&second), ready("True", "Ok", "", 60)),
        repository(&main(&own)),
    ];
    let said = shop.answer(&apart).fetched.unwrap();
    assert!(said.ends_with(&format!("(not on main@{new}'s line)")), "{said}");

    // How it is, and why it failed, is said anew and asks git nothing.
    let mut other = objects.clone();
    other[0] =
        kustomization(&main(&first), &main(&own), ready("False", "BuildFailed", "another", 1));
    let again = shop.question(&other);
    assert_eq!(again.asks, question.asks);
    assert_ne!(again.attempted(&shop.stands()), question.attempted(&shop.stands()));
}

#[test]
fn what_names_no_commit_here_is_said_so() {
    let (shop, _) = Shop::new();
    let said = |revision: &str| {
        let said = shop.answer(&[common::read(&web(revision, revision))]);
        assert_eq!((said.differs_from, said.since), (None, None));
        said.manifests
    };
    assert_eq!(said(ELSEWHERE), "manifests at 0123456, not in this checkout — fetch to compare");
    assert_eq!(said("1.4.2"), "Argo CD's synced revision isn't a commit (chart 1.4.2)");
    assert_eq!(said("20241105"), "Argo CD's synced revision isn't a commit (chart 20241105)");
    assert_eq!(said(""), "Argo CD hasn't synced a revision yet");
    // Nothing that a cluster says is an option.
    assert!(said("--upload-pack=x").contains("isn't a commit"));
    let asked = shop.asked.borrow();
    assert!(asked.iter().all(|it| !it.contains("upload-pack")), "{asked:?}");
}

#[test]
fn a_branch_that_isnt_here_is_compared_with_no_other() {
    let (shop, [first, ..]) = Shop::new();
    let mut whole = web(&first, &first);
    whole["spec"]["source"]["targetRevision"] = json!("release");
    let said = shop.answer(&[common::read(&whole)]);
    let short = &first[..7];
    assert_eq!(said.manifests, format!("manifests at {short}; this branch is 1 commit ahead"));
    assert_eq!(said.besides, ["origin/release isn't in this checkout — fetch to compare"]);
    assert_eq!((said.since, said.changed), (None, None));

    // A tag is one's own.
    shop.git(&["tag", "v1.4", &first]);
    whole["spec"]["source"]["targetRevision"] = json!("v1.4");
    let said = shop.answer(&[common::read(&whole)]);
    assert!(said.manifests.contains(", up to date with tag v1.4;"), "{}", said.manifests);
    // One that is held at a commit follows nothing.
    whole["spec"]["source"]["targetRevision"] = json!(first);
    assert!(shop.answer(&[common::read(&whole)]).besides.is_empty());
}

#[test]
fn the_paths_are_all_that_the_manifests_are_made_of() {
    let (shop, [first, ..]) = Shop::new();
    shop.write("base/web.yaml", "b");
    shop.write("shared/x.yaml", "x");
    let names = "resources: [web.yaml, ../../base, ../../../out, gone.yaml, \
                 https://git.acme.example/x?ref=1]\ncomponents:\n- git@git.acme.example:x\n\
                 images: [no]\n";
    shop.write("apps/web/kustomization.yaml", names);
    shop.commit("more");
    let mut whole = web(&first, &first);
    whole["metadata"] = with(
        whole["metadata"].take(),
        json!({ "annotations":
            { "argocd.argoproj.io/manifest-generate-paths": "/shared;.;../../nowhere" } }),
    );
    let said = shop.answer(&[common::read(&whole)]);
    let changed = said.changed.unwrap();
    assert_eq!(changed.under, "apps/web, shared, base");
    assert_eq!(
        changed.files,
        ["apps/web/kustomization.yaml", "apps/web/more.yaml", "base/web.yaml", "shared/x.yaml"]
    );
    assert_eq!(
        said.besides,
        [
            "2 remote entries of its kustomization.yaml not followed",
            "3 paths outside the checkout or not here left out",
        ]
    );
    // Too long, and none at all.
    shop.write("apps/web/kustomization.yaml", &"#".repeat(300 << 10));
    let said = shop.answer(&[common::read(&web(&first, &first))]);
    assert_eq!(said.besides, ["its kustomization.yaml is over 256 KB, not read"]);
    for text in ["", "{{ x }}", "resources: x", ": :\n\t-", "[a]"] {
        shop.write("apps/web/kustomization.yaml", text);
        assert!(shop.answer(&[common::read(&web(&first, &first))]).besides.is_empty(), "{text}");
    }
}

#[test]
fn of_many_files_the_first_are_kept() {
    let (shop, [first, ..]) = Shop::new();
    for at in 0..FILES + 5 {
        shop.write(&format!("apps/web/many/{at:03}.yaml"), "x");
    }
    shop.commit("many");
    let changed = shop.answer(&[common::read(&web(&first, &first))]).changed.unwrap();
    assert_eq!((changed.files.len(), changed.more), (FILES, 6));
    assert!(changed.to_string().starts_with(&format!("{} files", FILES + 6)));
}

#[test]
fn it_stands_elsewhere_when_somebody_fetches_or_commits() {
    let (shop, [_, second, own]) = Shop::new();
    let before = shop.stands();
    assert_eq!(before, shop.stands());
    assert_eq!(before.head, Commit::of(&own));
    assert_eq!(before.branch.as_deref(), Some("fix/orders"));
    shop.git(&["update-ref", "refs/remotes/origin/main", &own]);
    let fetched = shop.stands();
    assert_ne!(fetched, before);
    shop.git(&["checkout", "-q", "--detach", &second]);
    let detached = shop.stands();
    assert_eq!((detached.branch.as_deref(), detached.head), (None, Commit::of(&second)));
    let said = shop.answer(&[common::read(&web(&second, &second))]);
    assert!(said.manifests.ends_with("; HEAD is at it"), "{}", said.manifests);
    assert_eq!(said.differs_from, None);
}

#[test]
fn a_release_says_its_charts_commit_and_that_it_went_back() {
    let (shop, [first, second, _]) = Shop::new();
    let release = |chart: &str, ready: Value| {
        let spec = json!({ "chart": { "spec": { "chart": "./apps/web",
            "sourceRef": { "kind": "GitRepository", "name": "acme" } } } });
        let history = json!([{ "chartVersion": chart, "status": "deployed",
            "lastDeployed": common::ago(60), "name": "web", "namespace": "shop", "version": 2 }]);
        let status = json!({ "history": history, "lastAttemptedRevision": "1.5.0",
            "conditions": [ready] });
        common::read(&flux(Role::HelmRelease, "acme-web", spec, status))
    };
    let chart = format!("1.4.2+{}", &first[..12]);
    let back = ready("False", "RollbackSucceeded", "went back", 60);
    let source = repository(&format!("main@sha1:{second}"));
    let objects = [release(&chart, back), source.clone()];
    let question = Question::of(
        &objects[0],
        &Why::Repository { why: "x".into(), source: None },
        &shop.checkout(),
        &Peers::of(&objects),
        None,
    )
    .unwrap();
    let said = question.attempted(&shop.stands()).unwrap();
    assert!(said.starts_with("Flux tried 1.5.0 and failed: "), "{said}");
    assert!(said.ends_with("; rolled back to 1.4.2"), "{said}");
    let said = answer(&question.asks, &shop.stands(), &shop.root, &|words| shop.ask(words));
    assert!(said.manifests.starts_with(&format!("manifests at {}, 1 commit", &first[..7])));
    // Its path isn't here.
    assert_eq!(said.changed, None);
    let plain = [release("1.5.0", ready("True", "Ok", "", 60)), source];
    let why = Why::Repository { why: "x".into(), source: None };
    let question =
        Question::of(&plain[0], &why, &shop.checkout(), &Peers::of(&plain), None).unwrap();
    assert_eq!(question.attempted(&shop.stands()), None);
    let said = answer(&question.asks, &shop.stands(), &shop.root, &|words| shop.ask(words));
    assert_eq!(said.manifests, "Flux's applied revision isn't a commit (chart 1.5.0)");
}

/// Only these ever run, whatever a cluster says.
#[test]
fn git_is_only_read() {
    let (shop, [first, second, _]) = Shop::new();
    shop.answer(&[common::read(&web(&first, &second))]);
    let mut commands: BTreeMap<String, usize> = BTreeMap::new();
    for words in shop.asked.borrow().iter() {
        let command = words.split(' ').find(|it| !it.starts_with('-')).unwrap();
        *commands.entry(command.into()).or_default() += 1;
    }
    let commands: Vec<&str> = commands.keys().map(String::as_str).collect();
    assert_eq!(
        commands,
        ["diff", "for-each-ref", "merge-base", "rev-list", "rev-parse", "symbolic-ref"]
    );
    assert!(Path::new(&shop.root).join(".git").is_dir());
}

#[test]
fn which_commit_runs_is_told_by_an_images_tag() {
    let (shop, [first, second, own]) = Shop::new();
    let run = |words: Vec<String>| shop.run(&words.iter().map(String::as_str).collect::<Vec<_>>());
    let stands = Stands::read(&run).unwrap();
    let mut checkout = Checkout {
        root: shop.root.clone(),
        remotes: vec![Remote {
            name: "origin".into(),
            repository: Repository::of(SHOP).unwrap(),
            default_branch: Some("main".into()),
        }],
        branch: Some("fix/orders".into()),
    };
    let says = |images: &[&str], checkout: &Checkout| {
        let images: Vec<Tagged> = images.iter().filter_map(|it| Tagged::of("web", it)).collect();
        deployed::answer(&images, checkout, &stands, &run)
    };
    let image = |tag: &str| format!("registry.acme.example:5000/acme/web:{tag}");
    let short = &first[..7];

    let it = says(&[&image(&format!("main-{short}"))], &checkout);
    assert_eq!(
        it.words,
        format!("deployed {short}, 1 commit behind origin/main; this branch is 1 commit ahead")
    );
    assert_eq!(it.source.unwrap(), format!("from the image's tag (web: …/web:main-{short})"));
    assert_eq!(it.differs_from.unwrap().to_string(), first);
    assert!(it.is_of_last_fetch);

    let it = says(&[&image(&second)], &checkout);
    let words = format!(
        "deployed {}, up to date with origin/main; this branch is 1 commit ahead; it has 1 \
         commit this branch doesn't",
        &second[..7]
    );
    assert_eq!(it.words, words);

    let it = says(&[&image(&own)], &checkout);
    assert!(it.words.ends_with("; this branch is at it"), "{}", it.words);
    assert_eq!(it.differs_from, None);

    // One that the checkout has is said before one that it hasn't.
    let elsewhere = image(ELSEWHERE);
    let it = says(&[&elsewhere], &checkout);
    assert_eq!(it.words, "commit 0123456 is not in this checkout");
    assert!(says(&[&elsewhere, &image(&first)], &checkout).words.starts_with("deployed"));

    // The number of a build is no commit, unless there is one.
    for images in [&["web:20261105", "web:1.4.2", "web"][..], &[]] {
        let it = says(images, &checkout);
        assert_eq!(it.words, "no commit found in the images' tags");
        assert_eq!(it.source, None);
    }

    // Without a remote's own word for it, the branch that is here.
    checkout.remotes[0].default_branch = None;
    let it = says(&[&image(&first)], &checkout);
    assert!(it.words.contains(", 1 commit behind main;"), "{}", it.words);
}

/// Whoever pushed waits until it has the commit, or tried it and failed.
#[test]
fn an_object_is_waited_for_until_it_has_the_commit() {
    let (shop, [first, second, own]) = Shop::new();
    let head = Commit::of(&own).unwrap();
    let main = |commit: &str| format!("main@sha1:{commit}");
    let well = || common::ready("True", "ReconciliationSucceeded", "", 60);
    let run = |words| shop.ask(words);
    let before = [kustomization(&main(&first), &main(&first), well()), repository(&main(&first))];
    let lands = shop.question(&before).lands(&head).unwrap();
    let far = |it: &Object| lands.far(it, &run);
    assert_eq!(far(&before[0]), Far::NotYet(Some(first[..7].into())));
    assert_eq!(far(&kustomization(&main(&own), &main(&own), well())), Far::There);
    // Another branch's isn't it; one that was made from it is.
    let other = kustomization(&main(&second), &main(&second), well());
    assert_eq!(far(&other), Far::NotYet(Some(second[..7].into())));
    shop.write("notes", "three");
    let later = main(&shop.commit("later"));
    assert_eq!(far(&kustomization(&later, &later, well())), Far::There);
    // One that nobody fetched may have it: nobody here knows.
    let unknown = kustomization(&main(ELSEWHERE), &main(ELSEWHERE), well());
    assert_eq!(far(&unknown), Far::NotYet(Some(ELSEWHERE[..7].into())));
    let failed = common::ready("False", "BuildFailed", "no such file", 60);
    let failed = kustomization(&main(&first), &main(&own), failed);
    let Far::Failed(why) = far(&failed) else { panic!("{:?}", far(&failed)) };
    let (short, was) = (&own[..7], &first[..7]);
    assert!(why.starts_with(&format!("tried {short} and failed: ")), "{why}");
    assert!(why.ends_with(&format!("; {was} is still applied")), "{why}");

    // Argo CD says what it tried in its operation.
    let synced = common::read(&web(&first, &first));
    let lands = shop.question(std::slice::from_ref(&synced)).lands(&head).unwrap();
    assert_eq!(lands.far(&synced, &run), Far::NotYet(Some(first[..7].into())));
    assert_eq!(lands.far(&common::read(&web(&own, &own)), &run), Far::There);
    let mut tried = web(&first, &own);
    tried["status"]["operationState"] = json!({ "phase": "Failed", "message": "denied",
        "startedAt": common::ago(60), "finishedAt": common::ago(50),
        "operation": { "sync": { "revision": own } }, "syncResult": { "revision": own } });
    let far = lands.far(&common::read(&tried), &run);
    let wanted = format!("tried {short} and failed: denied; {was} is still synced");
    assert_eq!(far, Far::Failed(wanted));
    assert!(shop.asked.borrow().iter().all(|it| !it.starts_with("fetch")));
}
