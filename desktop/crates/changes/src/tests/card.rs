use overterm_git::diff::Kind;

use crate::card::*;

const STAGED: &str = "diff --git a/p.rs b/p.rs\nindex 1..2 100644\n--- a/p.rs\n+++ b/p.rs\n\
@@ -1,3 +1,3 @@\n one\n-two\n+TWO\n three\n";
const UNSTAGED: &str = "diff --git a/p.rs b/p.rs\nindex 2..3 100644\n--- a/p.rs\n+++ b/p.rs\n\
@@ -8,4 +8,5 @@\n eight\n-nine\n+NINE\n+nine and a half\n ten\n";

#[test]
fn each_hunk_has_its_patch_and_its_side() {
    let card = Card::uncommitted(STAGED, UNSTAGED, LINES, false);
    let heads: Vec<usize> =
        card.lines.iter().filter(|it| it.kind == Kind::Hunk).map(|it| it.id).collect();
    assert_eq!(heads.len(), 2);
    assert!(card.lines.iter().all(|it| it.kind != Kind::Meta));
    let (staged, unstaged) = (&card.hunks[&heads[0]], &card.hunks[&heads[1]]);
    assert_eq!((staged.side, unstaged.side), (Side::Staged, Side::Unstaged));
    assert!(
        staged.patch.starts_with("diff --git a/p.rs b/p.rs\n")
            && staged.patch.ends_with(" three\n")
    );
    assert!(unstaged.patch.contains("+nine and a half\n") && !unstaged.patch.contains("TWO"));
    assert_eq!(card.unstaged_from, Some(heads[1]));
    // Every changed line knows its hunk; context lines none.
    let changed = card.lines.iter().filter(|it| matches!(it.kind, Kind::Added | Kind::Removed));
    assert!(changed.clone().all(|it| card.hunk_of.contains_key(&it.id)));
    assert_eq!(card.hunk_of.len(), changed.count());
    assert!(
        staged.takes(Action::Unstage)
            && !staged.takes(Action::Stage)
            && !staged.takes(Action::Discard)
    );
    assert!(unstaged.takes(Action::Stage) && unstaged.takes(Action::Discard));
    // Only staged, or only not: nothing to say where one ends.
    assert_eq!(Card::uncommitted(STAGED, "", LINES, false).unstaged_from, None);
    assert_eq!(Card::uncommitted("", UNSTAGED, LINES, false).unstaged_from, None);
}

#[test]
fn an_untracked_files_hunk_is_staged_never_discarded() {
    let created = "diff --git a/n.rs b/n.rs\nnew file mode 100644\n--- /dev/null\n+++ b/n.rs\n@@ -0,0 +1,2 @@\n+a\n+b\n";
    let card = Card::uncommitted("", created, LINES, true);
    let hunk = card.hunks.values().next().unwrap();
    assert!(hunk.takes(Action::Stage) && !hunk.takes(Action::Discard));
}

#[test]
fn picks_stay_in_one_hunk_and_make_a_patch() {
    let card = Card::uncommitted(STAGED, UNSTAGED, LINES, false);
    let id = |text: &str| card.lines.iter().find(|it| it.text == text).unwrap().id;
    let mut picks = Picks::default();
    card.pick(&mut picks, id("NINE"), false);
    card.pick(&mut picks, id("nine and a half"), false);
    assert_eq!(picks.lines.len(), 2);
    // Pressed again, it is taken back; a context line is never picked.
    card.pick(&mut picks, id("NINE"), false);
    card.pick(&mut picks, id("ten"), false);
    assert_eq!(picks.lines.iter().copied().collect::<Vec<_>>(), [id("nine and a half")]);
    // Shift picks the range from the last one pressed: NINE, then up to nine.
    card.pick(&mut picks, id("nine"), true);
    assert_eq!(picks.lines.iter().copied().collect::<Vec<_>>(), [id("nine"), id("NINE")]);
    let made = card.picked_hunk(&picks, Action::Stage).unwrap();
    assert!(made.patch.contains("-nine\n+NINE\n ten"), "{}", made.patch);
    // A line of another hunk begins again; staged lines aren't staged twice.
    card.pick(&mut picks, id("TWO"), false);
    assert_eq!(picks.lines.len(), 1);
    let refused = card.picked_hunk(&picks, Action::Stage).unwrap_err();
    assert_eq!(refused, "Those lines are staged: unstage them first.");
    assert!(card.picked_hunk(&picks, Action::Unstage).is_ok());
    assert_eq!(
        card.picked_hunk(&Picks::default(), Action::Stage).unwrap_err(),
        "No lines are picked."
    );
}

#[test]
fn a_long_diff_is_cut_and_a_long_line_shortened() {
    let lines: String = (0..30).map(|it| format!("+{it}\n")).collect();
    let card = Card::parsing(&format!("diff --git a/a b/a\n@@ -0,0 +1,30 @@\n{lines}"), 10);
    assert!(card.is_cut && card.lines.len() <= 10);
    let card = Card::parsing(&format!("@@ -0,0 +1 @@\n+{}\n", "é".repeat(10_000)), LINES);
    assert_eq!(card.lines[1].text.chars().count(), LETTERS + 1);
    assert!(card.hunks.is_empty(), "a diff only to read has no patches");
}

#[test]
fn applying_reads_the_patch_from_its_input() {
    assert_eq!(Action::Stage.arguments(), ["apply", "--cached", "--whitespace=nowarn", "-"]);
    assert_eq!(
        Action::Unstage.arguments(),
        ["apply", "--cached", "--reverse", "--whitespace=nowarn", "-"]
    );
    assert_eq!(Action::Discard.arguments(), ["apply", "--reverse", "--whitespace=nowarn", "-"]);
}
