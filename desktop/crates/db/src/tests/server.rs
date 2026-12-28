//! A SQLite connection's Server page: its overview read while it shows, and
//! nothing while it doesn't.

use std::time::Duration;

use gpui::TestAppContext;

use super::{Stage, sqlite};
use crate::server::{Read, lines};

#[gpui::test]
fn the_server_page_reads_only_while_it_shows(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    let console = stage.console("1");
    stage.run(&console, "SELECT 1;");
    stage.ran(&console);
    assert!(stage.cx.update(|_, cx| console.read(cx).has_server(cx)), "SQLite has one");
    stage.cx.update(|_, cx| console.update(cx, |it, cx| it.toggle_server(cx)));
    let server = stage.cx.update(|_, cx| console.read(cx).server.clone()).unwrap();
    stage.until("read", |it| it.cx.update(|_, cx| server.read(cx).read.is_some()));
    let read = stage.cx.update(|_, cx| server.read(cx).read.clone()).unwrap();
    assert!(matches!(read, Read::Overview(_)), "{read:?}");
    let shown = lines(&read).unwrap();
    assert!(shown.len() > 1, "{shown:?}");
    // Read again while it shows.
    let before = stage.cx.update(|_, cx| server.read(cx).reads);
    stage.until("read again", |it| it.cx.update(|_, cx| server.read(cx).reads > before));
    // Hidden with its page: nothing more.
    stage.toggle();
    let hidden = stage.cx.update(|_, cx| server.read(cx).reads);
    for _ in 0..3 {
        stage.cx.executor().advance_clock(Duration::from_secs(6));
        stage.cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(stage.cx.update(|_, cx| server.read(cx).reads), hidden, "nothing read hidden");
    stage.toggle();
    stage.until("read when shown again", |it| it.cx.update(|_, cx| server.read(cx).reads > hidden));
}

#[gpui::test]
fn sqlite_has_no_users_page(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    let console = stage.console("1");
    stage.run(&console, "SELECT 1;");
    stage.ran(&console);
    assert!(!stage.cx.update(|_, cx| console.read(cx).has_users(cx)), "no users to list");
}
