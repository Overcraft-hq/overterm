//! Move to a Secret: a bearer token typed into the file as it is, kept in
//! the store as a secret of the environment picked, `{{token}}` in its
//! place. The test's own store, never the person's.

use gpui::TestAppContext;

use super::Stage;

#[gpui::test]
fn a_typed_token_moves_to_a_secret(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.shown();
    let request = stage.open("api/health.bru");
    stage.request(&request, |it, window, cx| {
        it.edit(
            |file| {
                file.set_auth_mode(overterm_api::request::AuthMode::Bearer);
                file.set_value("ghp_abcdefghijklmnopqrstuvwxyz0123456789", "token", "auth:bearer");
            },
            window,
            cx,
        );
        it.show_tab(crate::form::Tab::Auth, window, cx);
    });
    // No environment picked: nowhere to keep it, said.
    stage.cx.update(|window, _| window.refresh());
    stage.cx.run_until_parked();
    assert!(stage.cx.debug_bounds("secret offer").is_some());
    assert!(stage.cx.debug_bounds("move to secret").is_none());
    let root = stage.path("api");
    stage
        .cx
        .update(|_, cx| stage.hub.update(cx, |it, cx| it.pick(&root, Some("Local".into()), cx)));
    stage.press("move to secret");
    let text = stage.text(&request);
    assert!(text.contains("token: {{token}}"), "{text}");
    assert!(!text.contains("ghp_"), "{text}");
    let environment = stage.file_text("api/environments/Local.bru");
    assert!(environment.contains("vars:secret [\n  token\n]"), "{environment}");
    let kept = stage.cx.update(|_, cx| stage.hub.read(cx).secrets.value(&root, "Local", "token"));
    assert_eq!(kept.as_deref(), Some("ghp_abcdefghijklmnopqrstuvwxyz0123456789"));
    let said = stage.cx.update(|_, cx| request.read(cx).said.clone());
    assert!(said.unwrap().starts_with("Moved to {{token}}, a secret of “Local”"));
    assert!(stage.cx.update(|_, cx| request.read(cx).secret_offer(cx)).is_none());
}
