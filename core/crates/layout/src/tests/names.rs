use std::path::Path;

use crate::{PanePlace, PaneTitle};

fn given(name: Option<&str>, title: &str, directory: Option<&str>) -> (String, Option<String>) {
    let place = PanePlace {
        directory: directory.map(Path::new),
        home: Some(Path::new("/home/me")),
        shell: "zsh",
    };
    let is_here = |host: &str| host.split('.').next() == Some("desk");
    let PaneTitle { name, folder } = PaneTitle::new(name, title, place, is_here);
    (name, folder)
}

fn title(title: &str, directory: Option<&str>) -> (String, Option<String>) {
    given(None, title, directory)
}

fn says(name: &str, folder: Option<&str>) -> (String, Option<String>) {
    (name.into(), folder.map(Into::into))
}

#[test]
fn a_shell_at_its_prompt_is_the_program_then_its_folder() {
    let there = Some("/home/me/src/app");
    for shown in ["~/src/app", "/home/me/src/app", "app", ""] {
        assert_eq!(title(shown, there), says("zsh", Some("app")), "{shown}");
    }
    assert_eq!(title("~/My Work", Some("/home/me/My Work")), says("zsh", Some("My Work")));
    assert_eq!(title("~", Some("/home/me")), says("zsh", Some("~")));
    assert_eq!(title("/", Some("/")), says("zsh", Some("/")));
    assert_eq!(title(r"C:\Windows\cmd.exe", None), says("zsh", None));
    assert_eq!(title("", None), says("zsh", None));
}

#[test]
fn a_prompts_user_and_host_are_not_said_here() {
    let there = Some("/home/me/src/app");
    assert_eq!(title("me@desk:~/src/app", there), title("~/src/app", there));
    assert_eq!(title("me@desk.lan: ~", Some("/home/me")).0, "zsh");
    assert_eq!(title("me@desk:/tmp/a b", Some("/tmp/a b")).0, "zsh");
    // Elsewhere, which machine is the point, and the folder here says nothing.
    let web = "root@web-1:/var/www";
    assert_eq!(title(web, Some("/home/me")), says(web, None));
    assert_eq!(title("git@example.com:a/b.git", Some("/home/me")).1.as_deref(), Some("~"));
}

#[test]
fn a_program_keeps_its_title() {
    let there = Some("/home/me/src/app");
    assert_eq!(title("pnpm dev", there), says("pnpm dev", Some("app")));
    assert_eq!(title("./scripts/dev.sh", there), says("dev.sh", Some("app")));
    assert_eq!(title("nvim src/main.rs", None), says("nvim src/main.rs", None));
}

#[test]
fn a_name_given_by_hand_stays_and_is_not_said_twice() {
    let there = Some("/home/me/src/app");
    assert_eq!(given(Some("server"), "~/src/app", there), says("server", Some("app")));
    assert_eq!(given(Some("app"), "~/src/app", there), says("app", None));
}
