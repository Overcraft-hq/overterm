//! Vision reads a picture drawn by AppKit (`tests/pictures/secrets.png`:
//! three lines in a fixed-width font, 1400×480 px) and the masking boxes the
//! token and the secret value, their own parts of their lines, and nothing
//! else. Where Vision can't recognize text (CI's virtual Macs answer a bare
//! error) the picture is refused — the masking's own rule — and the test
//! says so and passes.

#![cfg(target_os = "macos")]

use overterm_simulator::ocr::{self, Failure};

const PICTURE: &[u8] = include_bytes!("pictures/secrets.png");
/// Where each word was drawn: x, y, width, height in pixels, top-left.
const TOKEN_WORD: [u32; 4] = [40, 68, 135, 52];
const TOKEN: [u32; 4] = [203, 68, 1087, 52];
const ENV_WORD: [u32; 4] = [40, 188, 81, 52];
const VALUE: [u32; 4] = [148, 188, 598, 52];
const PLAIN: [[u32; 4]; 3] = [[40, 308, 190, 52], [257, 308, 163, 52], [447, 308, 108, 52]];

#[test]
fn a_drawn_picture_has_its_token_and_value_boxed_and_nothing_else() {
    let values = vec!["shot-secret-value-1234".to_owned()];
    let shot = match ocr::mask(PICTURE.to_vec(), Some(&values), overterm_simulator_kit::recognize) {
        Ok(shot) => shot,
        Err(Failure::Recognition(why)) => {
            println!("ocr: skipped, Vision can't recognize text on this machine: {why}");
            return;
        }
        Err(other) => panic!("{other}"),
    };
    assert!(shot.masked);
    assert_eq!(shot.hidden, 2, "{}", shot.caption());
    let picture = image::load_from_memory(&shot.png).unwrap().to_rgba8();
    let boxed = |x: u32, y: u32| picture.get_pixel(x, y).0 == overterm_browser::screenshot::BOX;
    let middle = |it: [u32; 4]| boxed(it[0] + it[2] / 2, it[1] + it[3] / 2);
    assert!(middle(TOKEN), "the token is boxed");
    assert!(middle(VALUE), "the value is boxed");
    assert!(!middle(TOKEN_WORD), "the word before the token is not");
    assert!(!middle(ENV_WORD), "the word before the value is not");
    assert!(!PLAIN.into_iter().any(middle), "the plain line is not");
    // The token's ends too, not only its middle.
    let mid_y = TOKEN[1] + TOKEN[3] / 2;
    assert!(boxed(TOKEN[0] + 6, mid_y));
    assert!(boxed(TOKEN[0] + TOKEN[2] - 6, mid_y));
}

#[test]
fn what_isnt_a_picture_is_never_read() {
    assert_eq!(
        ocr::mask(b"not a png".to_vec(), Some(&[]), overterm_simulator_kit::recognize),
        Err(Failure::Unreadable)
    );
}
