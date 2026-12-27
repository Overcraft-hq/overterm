//! In which checkouts an agent is started without Terraform's writes.

use overterm_terraform_agents::{Found, Mark};

use crate::office::{Office, S3};

const NAMED_AFTER_IT: &str = "envs/prod";

fn office() -> Office {
    let office = Office::new();
    office.desk.has("envs/prod/main.tf", S3);
    office.commit();
    office
}

#[test]
fn nothing_is_production_by_its_name_and_nothing_is_read_for_it() {
    let office = office();
    let (guards, top) = (office.guards(), office.desk.checkout());
    assert!(!guards.applies(&top));
    assert_eq!(guards.look(&top), Found::None);
    assert!(!guards.applies(&office.desk.home()), "nor anywhere else");
}

#[test]
fn what_nobody_has_read_yet_is_guarded_once_something_is_marked() {
    let office = office();
    let (guards, top) = (office.guards(), office.desk.checkout());
    office.production("another/checkouts");
    assert!(guards.applies(&top));
    assert_eq!(guards.look(&top), Found::None);
    assert!(!guards.applies(&top));

    office.production(NAMED_AFTER_IT);
    assert!(guards.applies(&top), "it was read under other marks");
    assert_eq!(guards.look(&top), Found::Production(vec![NAMED_AFTER_IT.to_owned()]));
    assert!(guards.applies(&top));

    office.mark(NAMED_AFTER_IT, Mark::default());
    assert!(guards.applies(&top));
    assert_eq!(guards.look(&top), Found::None);
    assert!(!guards.applies(&top));
}

/// The app has just begun, or its settings can't be read. It can't say that nothing is
/// marked, and `mark` calls every root harmless meanwhile.
#[test]
fn while_the_marks_arent_read_everything_is_guarded() {
    let office = office();
    let (guards, top) = (office.guards(), office.desk.checkout());
    office.has_read_marks(false);
    assert!(guards.applies(&top));
    assert_eq!(guards.look(&top), Found::NotKnown);
    assert!(guards.applies(&top), "looking changes nothing");
    // Read, and nothing is marked.
    office.has_read_marks(true);
    assert!(!guards.applies(&top));

    // What was found before counts again only under the same marks.
    office.production("another/checkouts");
    assert_eq!(guards.look(&top), Found::None);
    office.has_read_marks(false);
    assert!(guards.applies(&top));
    office.production(NAMED_AFTER_IT);
    office.has_read_marks(true);
    assert!(guards.applies(&top));
}

/// Another branch has it. Whoever starts an agent looks before.
#[test]
fn a_look_before_each_start_sees_what_has_come() {
    let office = Office::new();
    let (guards, top) = (office.guards(), office.desk.checkout());
    office.production(NAMED_AFTER_IT);
    assert_eq!(guards.look(&top), Found::None);
    office.desk.has("envs/prod/main.tf", S3);
    assert_eq!(guards.look(&top), Found::Production(vec![NAMED_AFTER_IT.to_owned()]));
    assert!(guards.applies(&top));
}

#[test]
fn a_mark_of_one_workspace_guards_whichever_is_selected() {
    let office = Office::new();
    office.desk.has("envs/dev/main.tf", "resource \"acme_disk\" \"a\" {}\n");
    office.desk.has("envs/dev/terraform.tfstate.d/live/terraform.tfstate", "{}");
    office.commit();
    let (guards, top) = (office.guards(), office.desk.checkout());
    office.production("envs/dev");
    office.only_in("envs/dev", "live");
    assert_eq!(guards.look(&top), Found::Production(vec!["envs/dev".to_owned()]));
}

#[test]
fn what_cannot_be_read_may_be_production() {
    let office = office();
    let (guards, top) = (office.guards(), office.desk.checkout());
    office.production("another/checkouts");
    office.desk.has("envs/prod/main.tf", "terraform {\n  backend \"s3\" {\n");
    assert_eq!(guards.look(&top), Found::NotKnown);
    assert!(guards.applies(&top));
    // No repository, and the person's home.
    std::fs::create_dir_all(office.desk.home()).unwrap();
    for folder in [office.desk.home(), top.join("missing")] {
        assert_eq!(guards.look(&folder), Found::NotKnown, "{folder:?}");
        assert!(guards.applies(&folder));
    }
}

#[test]
fn a_root_that_an_agent_makes_a_module_of_stays_production() {
    let office = office();
    let (guards, top) = (office.guards(), office.desk.checkout());
    office.desk.has("envs/prod/main.tf", "resource \"acme_disk\" \"a\" {}\n");
    office.desk.has("envs/dev/more.tf", "module \"a\" {\n  source = \"../prod\"\n}\n");
    office.commit();
    office.production(NAMED_AFTER_IT);
    assert_eq!(guards.look(&top), Found::Production(vec![NAMED_AFTER_IT.to_owned()]));
}

#[test]
fn terragrunts_units_count_too() {
    let office = office();
    let (guards, top) = (office.guards(), office.desk.checkout());
    office.desk.has("live/net/terragrunt.hcl", "terraform {\n  source = \"../../envs/dev\"\n}\n");
    office.commit();
    office.production("live/net");
    assert_eq!(guards.look(&top), Found::Production(vec!["live/net".to_owned()]));
}
