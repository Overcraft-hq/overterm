//! `overterm-masking` against what Swift's `GitRemoteURL` answered
//! (`Tests/Answers/masking`, `MaskingAnswerTests`). The rest of the area's
//! files — `Secrets`' names, tokens and arguments — are read by the Rust
//! side as `masking` comes to do the same (#156).

use overterm_masking::url;
use serde_json::json;

#[test]
fn an_address_without_its_userinfo() {
    overterm_answers::load("masking", "url-without-userinfo")
        .check(|input| json!(url::without_userinfo(overterm_answers::text(input, "url"))));
}

#[test]
fn a_text_without_any_addresss_userinfo() {
    overterm_answers::load("masking", "text-without-userinfo")
        .check(|input| json!(url::without_credentials(overterm_answers::text(input, "text"))));
}

#[test]
fn a_garbled_address_is_still_read() {
    overterm_answers::load("masking", "url-without-userinfo")
        .survives("url", 64, |it| url::without_userinfo(it).into_owned());
    overterm_answers::load("masking", "text-without-userinfo")
        .survives("text", 64, |it| url::without_credentials(it).into_owned());
    overterm_answers::load("masking", "mask-tokens")
        .survives("text", 64, |it| overterm_masking::scrub(it).into_owned());
}

#[test]
fn credentials_in_text() {
    overterm_answers::load("masking", "scrub")
        .check(|input| json!(overterm_masking::scrub(overterm_answers::text(input, "text"))));
}

#[test]
fn which_names_are_secret() {
    overterm_answers::load("masking", "secret-names").check(|input| {
        let name = overterm_answers::text(input, "name");
        json!({"secret": overterm_masking::names::is_secret(name), "column": overterm_masking::names::is_secret_column(name)})
    });
}

#[test]
fn an_addresss_password() {
    overterm_answers::load("masking", "mask-url").check(|input| {
        let text = overterm_answers::text(input, "text");
        json!({"one": overterm_masking::names::mask_url(text), "every": overterm_masking::names::mask_urls(text)})
    });
}

#[test]
fn tokens_by_their_shape() {
    let answers = overterm_answers::load("masking", "mask-tokens");
    answers.check(|input| {
        let (text, count) =
            overterm_masking::tokens::mask_tokens(overterm_answers::text(input, "text"));
        json!({"text": text, "count": count})
    });
    answers.survives("text", 256, overterm_masking::tokens::mask_tokens);
    overterm_answers::load("masking", "secret-names").survives(
        "name",
        256,
        overterm_masking::names::is_secret_column,
    );
    overterm_answers::load("masking", "mask-url").survives(
        "text",
        256,
        overterm_masking::names::mask_urls,
    );
}

#[test]
fn passwords_in_a_commands_arguments() {
    let answers = overterm_answers::load("masking", "mask-arguments");
    answers.check(|input| {
        json!(overterm_masking::arguments::mask_arguments(&overterm_answers::texts(input, "words")))
    });
}

#[test]
fn scripts_and_places_in_arguments() {
    let answers = overterm_answers::load("masking", "mask-arguments-scripts");
    answers.check(|input| {
        json!(overterm_masking::arguments::mask_arguments(&overterm_answers::texts(input, "words")))
    });
}

#[test]
fn garbled_arguments_never_take_masking_down() {
    for name in ["mask-arguments", "mask-arguments-scripts"] {
        for case in overterm_answers::load("masking", name).cases() {
            let joined = overterm_answers::texts(&case.input, "words").join("\u{1F}");
            for seed in 0..64 {
                let garbled = overterm_answers::garble(&joined, seed ^ ((case.line as u64) << 32));
                let words: Vec<String> = garbled.split('\u{1F}').map(str::to_owned).collect();
                let fell = std::panic::catch_unwind(|| {
                    overterm_masking::arguments::mask_arguments(&words)
                })
                .is_err();
                assert!(!fell, "{name} line {} seed {seed}: {words:?}", case.line);
            }
        }
    }
}
