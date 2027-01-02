//! A name that leads elsewhere by now: nothing goes on under it.

use gpui::AppContext as _;

use super::*;

const CONTEXTS: &str = "contexts:
- {name: fake-dev, context: {cluster: shop, user: nobody, namespace: shop}}
- {name: fake-prod, context: {cluster: shop, user: nobody, namespace: payments}}
current-context: fake-dev
";
const CLUSTER: &str = "clusters: [{name: shop, cluster: {server: 'https://shop.acme.example'}}]\n";
const USER: &str = "users: [{name: nobody, user: {token: ghp_fake}}]\n";

/// Of three files the first names the contexts and the cluster, the second the user, and the
/// third has another cluster and another user of the same names.
struct Files(Stage, PathBuf);

impl Files {
    fn new(cx: &mut TestAppContext) -> Self {
        let kubeconfigs = ["user", "others"].map(|it| format!("~/.kube/{it}")).to_vec();
        let stage = Stage::with(Options { kubeconfigs, ..options() }, cx);
        let folder = stage
            .clusters
            .read_with(&stage.cx, |it, _| it.platform().folders().path(Folder::Home).join(".kube"));
        let mut files = Self(stage, folder);
        files.write("config", &format!("{CONTEXTS}{CLUSTER}"));
        files.write("user", USER);
        files.write("others", &format!("{CLUSTER}{}", USER.replace("fake", "other")));
        files.0.toggle();
        files.0.until("its pods are there", |it| it.names() == ["cart-7f9", "desk-2b1"]);
        files
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.1.join(name), text).unwrap();
    }
}

#[gpui::test]
fn a_page_doesnt_go_on_under_a_name_that_leads_elsewhere(cx: &mut TestAppContext) {
    let mut files = Files::new(cx);
    // The next file has a user of that name, who signs in the same way.
    files.write("user", "{ a: [");
    files.0.until("it stops", |it| it.update(|it, _, _| it.looks.is_none()));
    let opened = files.0.doors.lock().unwrap().opened.len();
    files.0.until("nothing is asked any more", |it| it.fake.watches() == 0);
    files.0.cx.executor().advance_clock(Duration::from_secs(60));
    files.0.cx.run_until_parked();
    assert!(files.0.names().is_empty());
    assert_eq!(files.0.doors.lock().unwrap().opened.len(), opened);
    let was = files.0.update(|it, _, cx| it.moved(cx).map(overterm_kube::Context::moved));
    assert!(was.unwrap().contains("fake-dev isn't the cluster and user you picked any more"));
    // Who picks it again means the one it is now.
    files.0.update(|it, _, cx| it.pick_context("fake-dev", cx));
    files.0.until("it is there again", |it| it.names().len() == 2);
}

#[gpui::test]
fn a_page_goes_to_no_other_where_its_context_is_gone(cx: &mut TestAppContext) {
    let mut files = Files::new(cx);
    let text = format!("{CONTEXTS}{CLUSTER}");
    files.write("config", &text.replace("name: fake-dev", "name: gone"));
    files.0.until("it stops", |it| it.update(|it, _, _| it.looks.is_none()));
    assert!(files.0.names().is_empty());
    // The same as it was is what was picked.
    files.write("config", &text);
    files.0.until("it goes on", |it| it.names().len() == 2);
}

/// The sheet was open meanwhile.
#[gpui::test]
fn a_tasks_terminal_goes_to_the_context_that_was_offered(cx: &mut TestAppContext) {
    let mut files = Files::new(cx);
    let (clusters, here) = (files.0.clusters.clone(), files.1.clone());
    let offered = clusters.update(&mut files.0.cx, |it, cx| it.for_tasks(&here, cx));
    let offered = files.0.cx.foreground_executor().clone().block_test(offered).unwrap();
    let way = offered.choices.into_iter().find(|it| it.name == "fake-dev").unwrap().way;
    let pin = |files: &mut Files, way: Option<&str>| {
        let pin =
            clusters.update(&mut files.0.cx, |it, cx| it.task_pin("fake-dev", way, &here, cx));
        files.0.cx.foreground_executor().clone().block_test(pin)
    };
    assert_eq!(pin(&mut files, Some(&way)).unwrap().way.as_ref(), Some(&way));
    std::fs::remove_file(files.1.join("user")).unwrap();
    let why = pin(&mut files, Some(&way)).unwrap_err();
    assert!(why.contains("fake-dev isn't the cluster and user you picked any more"), "{why}");
    // One that is known by its name alone is whatever has it.
    assert_ne!(pin(&mut files, None).unwrap().way.unwrap(), way);
}

/// The Swift app saves the names and the files, and no way.
#[gpui::test]
fn a_swift_pin_is_lost_where_one_of_its_files_cant_be_read(cx: &mut TestAppContext) {
    let mut files = Files::new(cx);
    let clusters = files.0.clusters.clone();
    let pane = files.0.cx.new(|_| ());
    let context =
        clusters.read_with(&files.0.cx, |it, _| it.contexts.get("fake-dev").cloned()).unwrap();
    let saved = overterm_layout::SavedPin { way: None, ..crate::pin_to(&context, None) };
    let user = files.1.join("user").to_str().unwrap().to_owned();
    assert!(saved.kubeconfigs.contains(&user), "{:?}", saved.kubeconfigs);
    let goes = |files: &mut Files, pin: &overterm_layout::SavedPin| {
        let again = clusters.update(&mut files.0.cx, |it, cx| {
            it.comes_back(&pane, pin.clone(), cx);
            it.pins_again(pane.entity_id(), cx)
        });
        files.0.cx.foreground_executor().clone().block_test(again)
    };
    goes(&mut files, &saved).unwrap();
    // The next file has a user of that name.
    files.write("user", "{ a: [");
    let why = goes(&mut files, &saved).unwrap_err();
    let says = format!("{user} can't be read now, and what fake-dev is may stand there.");
    assert_eq!(why, says);
    // One whose path only begins like it is another file.
    let kubeconfigs = saved.kubeconfigs.iter().filter(|it| **it != user).cloned();
    let longer = [format!("{user}-2"), format!("{user} 2")];
    let kubeconfigs = kubeconfigs.chain(longer).collect();
    goes(&mut files, &overterm_layout::SavedPin { kubeconfigs, ..saved }).unwrap();
}

#[gpui::test]
fn a_yes_to_a_terminal_is_for_the_context_that_was_asked_about(cx: &mut TestAppContext) {
    for is_moved in [false, true] {
        let mut files = Files::new(cx);
        files.0.update(|it, window, cx| it.ask_for_terminal("fake-prod", window, cx));
        let window = files.0.window;
        files.0.until("it asks", |it| {
            window.read_with(&it.cx, |it, cx| it.confirmation(cx).is_some()).unwrap()
        });
        // Nobody has looked at the files since.
        if is_moved {
            std::fs::remove_file(files.1.join("user")).unwrap();
        }
        files.0.keys("enter");
        if !is_moved {
            files.0.until("it is opened", |it| it.host.typed.borrow().len() == 1);
            continue;
        }
        let corner = |it: &mut Stage| window.read_with(&it.cx, |it, _| it.corner_words()).unwrap();
        files.0.until("it says so", |it| corner(it).is_some());
        let says = corner(&mut files.0).unwrap();
        assert!(says.contains("fake-prod isn't the cluster and user you picked"), "{says}");
        assert!(files.0.host.typed.borrow().is_empty());
    }
}
