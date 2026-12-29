//! From a process to what is elsewhere, and the list as a file.

use super::verbs::desk;
use super::*;
use crate::keys::{NO_TAB, NOTHING_CHOSEN, SEVERAL_CHOSEN};
use crate::leading::{Lead, To};

#[gpui::test]
fn a_process_leads_to_its_folder_and_its_tab(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    let to = |it: &mut super::verbs::Desk, lead| it.read(|it| it.leads_to(lead));
    assert_eq!(to(&mut it, Lead::Terminal), Err(NOTHING_CHOSEN.to_owned()));
    // The folder is read of what is looked at alone.
    it.choose(&[1_102]);
    it.until(|it| to(it, Lead::Folder).is_ok());
    let shop = std::path::PathBuf::from("/home/ann/work/shop");
    assert_eq!(to(&mut it, Lead::Folder), Ok(To::Shows(shop.clone())));
    assert_eq!(to(&mut it, Lead::Terminal), Ok(To::Terminal(shop)));
    let tabs = it.tabs();
    it.cx.simulate_keystrokes("e");
    it.cx.run_until_parked();
    assert_eq!(it.tabs(), tabs + 1);

    // Its tab, in front with its Tab Info. The page went away for the terminal.
    it.cx.simulate_keystrokes(super::verbs::OPENS);
    it.until(|it| it.read(|it| !it.items().is_empty()));
    it.choose(&[1_102]);
    it.page.update_in(&mut it.cx, |it, window, cx| it.leads(Lead::Info, window, cx));
    it.cx.run_until_parked();
    let tags = it.hands.tags.borrow().clone();
    let fronts = |it: &mut Workspace, _: &mut gpui::Window, _: &mut gpui::Context<Workspace>| {
        let is_it = |it: &(_, &Entity<TerminalPane>)| {
            tags.get(&it.1.entity_id()).is_some_and(|it| **it == *"pane-a")
        };
        (it.tabs().selected_id(), it.terminals().find(is_it).map(|it| it.0))
    };
    let (front, own) = it.window.update(&mut it.cx, fronts).unwrap();
    assert!(own.is_some() && front == own);
    assert_eq!(it.info.borrow().as_slice(), own.as_slice());

    it.cx.simulate_keystrokes(super::verbs::OPENS);
    it.until(|it| it.read(|it| !it.items().is_empty()));
    it.choose(&[1_300, 1_102]);
    assert_eq!(to(&mut it, Lead::Program), Err(SEVERAL_CHOSEN.to_owned()));
    it.cx.simulate_keystrokes("] ] ]");
    // One of no tab, which a filter shows in its folded group.
    it.page.update(&mut it.cx, |it, cx| it.set_filter("name:Notes", cx));
    let is_listed = |it: &ActivityPage| {
        let id = overterm_activity::list::Fold::Process(it.census_id(1_400));
        it.made().is_some_and(|made| made.places.contains_key(&At::fold(id)))
    };
    it.until(|it| it.read(is_listed));
    it.choose(&[1_400]);
    assert_eq!(to(&mut it, Lead::Info), Err(NO_TAB.to_owned()));
    let program = "/Applications/Notes.app/Contents/MacOS/Notes";
    assert_eq!(to(&mut it, Lead::Program), Ok(To::Shows(program.into())));
}

/// They only read, so they run at once; each in a tab of its own.
#[cfg(unix)]
#[gpui::test]
fn the_systems_own_tools_run_in_a_tab(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.choose(&[1_102]);
    it.page.update_in(&mut it.cx, |it, window, cx| it.leads(Lead::OpenFiles, window, cx));
    it.cx.simulate_keystrokes("s");
    it.cx.run_until_parked();
    let mut wanted = vec![("lsof -nP -p 1102".to_owned(), true)];
    if cfg!(target_os = "macos") {
        wanted.push(("sample 1102 5 -file /dev/stdout".to_owned(), true));
    } else {
        assert_eq!(it.said().unwrap(), "This system has no such tool");
    }
    assert_eq!(*it.hands.typed.borrow(), wanted);
}

#[gpui::test]
fn the_list_is_written_as_it_is_drawn(cx: &mut TestAppContext) {
    let mut it = open(cx);
    let folder = tempfile::tempdir().unwrap();
    let writes = |it: &mut Stage<'_>, name: &str| {
        let to = folder.path().join(name);
        it.page.update(it.cx, |it, cx| it.export_list(cx));
        it.cx.run_until_parked();
        it.cx.simulate_new_path_selection(|_| Some(to.clone()));
        it.until(|it| it.said().is_some_and(|it| it.starts_with("Saved to")));
        std::fs::read_to_string(to).unwrap()
    };
    let processes = writes(&mut it, "processes.csv");
    assert!(processes.lines().any(|it| it.starts_with("node,")), "{processes}");
    assert!(!processes.contains("s3cret"), "{processes}");
    it.press("2");
    it.until(|it| it.read(|it| it.made().is_some_and(|it| !it.page.ports.is_empty())));
    let ports = writes(&mut it, "ports.csv");
    let listed = it.read(|it| it.text_of_list().rows.len());
    assert_eq!(ports.lines().count(), listed + 1);
    assert!(ports.contains("5173"), "{ports}");
}
