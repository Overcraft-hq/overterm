//! The symbols' outlines, read from the file inside the app.

use overterm_fonts::outline::{Piece, Symbols};

#[test]
fn an_icon_has_an_outline_and_what_the_font_lacks_has_none() {
    let symbols = Symbols::new().unwrap();
    assert_eq!(symbols.height(), (1638.0 / 2048.0, 410.0 / 2048.0));
    for char in ['\u{f015}', '\u{f408}', '\u{f0a1e}', '\u{2630}'] {
        let outline = symbols.outline(char).unwrap();
        assert!((0.3..2.5).contains(&outline.advance), "{char:?} {}", outline.advance);
        assert!(matches!(outline.pieces.first(), Some(Piece::Move(..))));
        assert_eq!(outline.pieces.last(), Some(&Piece::Close));
    }
    assert!(symbols.outline('a').is_none());
}
