//! The Settings tab: Bruno's own keys in the file's settings block, and an
//! HTTPS host's certificate let through for this collection — kept in
//! Overterm's folder, every send of the collection then taking it.

use gpui::TestAppContext;

use super::Stage;

#[gpui::test]
fn the_settings_tab_writes_the_files_settings_and_an_exception(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.shown();
    let request = stage.open("api/health.bru");
    stage.request(&request, |it, window, cx| {
        it.edit(|file| crate::form::set_url(file, "https://Local.Test:8443/health"), window, cx);
        it.show_tab(crate::form::Tab::Settings, window, cx);
    });
    stage.press("encode url");
    assert!(stage.text(&request).contains("encodeUrl: false"));
    let timeout = stage.cx.update(|_, cx| request.read(cx).timeout.clone());
    let typed = |stage: &mut Stage, text: &str| {
        stage.cx.update(|_, cx| {
            timeout.update(cx, |it, cx| {
                it.set_text(text, cx);
                cx.emit(overterm_field::FieldEvent::Changed);
            })
        });
    };
    typed(&mut stage, "1500");
    stage.cx.run_until_parked();
    assert!(stage.text(&request).contains("timeout: 1500"), "{}", stage.text(&request));
    typed(&mut stage, "");
    stage.cx.run_until_parked();
    assert!(!stage.text(&request).contains("timeout:"), "the app's again");

    // The host let through: in Overterm's folder, taken by every send.
    let unverified = |stage: &mut Stage| {
        stage.cx.update(|_, cx| {
            let ask = request.read(cx).ask();
            stage.hub.read(cx).setup(&ask).options.unverified_hosts
        })
    };
    assert!(unverified(&mut stage).is_empty());
    stage.press("tls exception");
    assert_eq!(unverified(&mut stage).into_iter().collect::<Vec<_>>(), ["local.test"]);
    let collection = stage.path("api");
    let kept = stage.cx.update(|_, cx| stage.hub.read(cx).tls().relaxed(&collection));
    assert!(kept.contains("local.test"));
    assert!(!stage.text(&request).contains("local.test\n"), "nothing in the collection's files");
    stage.press("tls exception");
    assert!(unverified(&mut stage).is_empty());
}

#[gpui::test]
fn docs_read_as_they_render(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.shown();
    let request = stage.open("api/users/list.bru");
    stage.request(&request, |it, window, cx| it.show_tab(crate::form::Tab::Docs, window, cx));
    let live = stage.cx.update(|_, cx| {
        request.read(cx).shown.iter().any(|it| match it {
            crate::request::Shown::Text { block, editor } => {
                block == "docs" && editor.read(cx).is_live_preview()
            }
            _ => false,
        })
    });
    assert!(live, "the docs' editor draws Markdown as it renders");
}
