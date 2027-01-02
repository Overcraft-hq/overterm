//! **One Stop is one interrupt at terraform**, whichever run it is and however often it is
//! pressed. At the second one terraform gives up without tidying, so a run that hears two
//! loses what the first was for. Of an apply [`crate::apply`] says the same.

use futures::executor::block_on;
use overterm_terraform_run::{Ask, Going, Work};

use crate::desk::{Desk, eventually};

const S3: &str =
    "terraform {\n  backend \"s3\" {\n    bucket = \"acme\"\n    key = \"a\"\n  }\n}\n";
const REAL_TEST: &str = "run \"makes\" {}\n";

fn stopped_once<W: Work>(desk: &Desk, going: Going<W>) {
    eventually("it can hear", || desk.bin().join("ready").exists());
    let stopper = going.stopper();
    assert!(stopper.cut_off().is_none(), "nobody has stopped it");
    for _ in 0..3 {
        going.stop();
        stopper.stop();
    }
    assert_eq!(desk.interrupts(1), 1);
    assert!(stopper.cut_off().is_some());
    assert_eq!(desk.interrupts(2), 2, "a person has said so");
    desk.says("go", "");
    assert!(block_on(going.ended()).unwrap().was_cut_off);
}

#[test]
fn a_plan_hears_one() {
    let desk = Desk::new();
    let root = desk.root("envs/dev", S3);
    desk.hears("plan");
    let (terraform, file) = (desk.terraform(), desk.runs(&["bin"]).plan_file().unwrap());
    let going =
        block_on(async { terraform.plan(&root, &Ask::default(), file).await.unwrap().await });
    stopped_once(&desk, going);
}

#[test]
fn an_init_hears_one() {
    let desk = Desk::new();
    let root = desk.root("envs/dev", S3);
    desk.hears("init");
    let terraform = desk.terraform();
    let going = block_on(async { terraform.init(&root, &[]).await.unwrap().await });
    stopped_once(&desk, going);
}

#[test]
fn a_test_hears_one() {
    let desk = Desk::new();
    desk.has("envs/dev/a.tftest.hcl", REAL_TEST);
    let root = desk.root("envs/dev", "resource \"acme_disk\" \"a\" {}\n");
    desk.hears("test");
    let checkout = desk.open();
    let agreed = checkout.tests(&desk.folder(), None).unwrap().reaches();
    assert!(!agreed.is_empty(), "it makes real things");
    let going = block_on(desk.terraform().test(&root, &checkout, None, &agreed)).unwrap();
    stopped_once(&desk, going);
}

/// The warden, which looks after the app's children, has their group before it too.
#[test]
fn it_is_one_with_a_warden_too() {
    let desk = Desk::launching();
    let root = desk.root("envs/dev", S3);
    desk.hears("plan");
    let (terraform, file) = (desk.terraform(), desk.runs(&["bin"]).plan_file().unwrap());
    let going =
        block_on(async { terraform.plan(&root, &Ask::default(), file).await.unwrap().await });
    stopped_once(&desk, going);
}
