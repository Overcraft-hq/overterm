//! What an agent is told, and by whom: the words themselves are the core's to test.

use std::path::Path;

use overterm_agents::brief::With;

use super::verbs::desk;
use super::*;

#[gpui::test]
fn a_process_is_told_of_in_whole_to_its_checkouts_agents_alone(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.press(1_101, "a");
    let brief = it.briefs.take().pop().unwrap();
    assert!(brief.is_made && brief.subject.contains("pid 1101"), "{brief:?}");
    assert_eq!(brief.folder.as_deref(), Some(Path::new("/home/ann/work/shop")));
    let all = brief.prompt(&brief.question, With::default()).text;
    assert!(all.contains("npm run dev") && !all.contains("s3cret"), "{all}");
    let less = brief.told_elsewhere().unwrap().prompt("", With::default()).text;
    assert!(less.contains("npm") && !less.contains("npm run dev"), "{less}");
    assert!(!less.contains("work/shop"), "{less}");
}

/// Several, or none: the list, which is told alike to all.
#[gpui::test]
fn a_list_is_told_of_as_a_whole(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.choose(&[1_101, 1_202]);
    it.cx.simulate_keystrokes("a");
    it.cx.run_until_parked();
    let brief = it.briefs.take().pop().unwrap();
    assert!(brief.subject.contains("selected"), "{}", brief.subject);
    assert!(brief.folder.is_none() && brief.elsewhere.is_none());
    let text = brief.prompt("", With::default()).text;
    assert!(text.contains("2 processes") && text.contains("cargo"), "{text}");
    assert!(!text.contains("claude") && !text.contains("run dev"), "{text}");

    it.cx.simulate_keystrokes("2");
    it.until(|it| it.read(|it| it.made().is_some_and(|it| !it.page.ports.is_empty())));
    it.cx.simulate_keystrokes("a");
    it.cx.run_until_parked();
    let brief = it.briefs.take().pop().unwrap();
    assert!(brief.prompt("", With::default()).text.contains(":5173"), "{brief:?}");
}
