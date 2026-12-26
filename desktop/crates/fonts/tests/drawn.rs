//! What the system's own text drawing makes of the fonts.

#![cfg(any(target_os = "macos", target_os = "linux"))]

use gpui::{
    Font, FontFallbacks, FontId, FontRun, FontStyle, FontWeight, GlyphId, PlatformTextSystem,
    RenderGlyphParams, font, point, px,
};
use overterm_fonts::{SYMBOLS, TEXT, register};

#[cfg(target_os = "macos")]
fn system() -> impl PlatformTextSystem {
    let system = gpui_platform_apple::AppleTextSystem::new();
    register(|fonts| system.add_fonts(fonts)).unwrap();
    system
}

#[cfg(target_os = "linux")]
fn system() -> impl PlatformTextSystem {
    let system = gpui_renderer_wgpu::CosmicTextSystem::new_without_system_fonts("none");
    register(|fonts| system.add_fonts(fonts)).unwrap();
    system
}

fn styled(weight: FontWeight, style: FontStyle) -> Font {
    let fallbacks = Some(FontFallbacks::from_fonts(vec![TEXT.into(), SYMBOLS.into()]));
    Font { weight, style, fallbacks, ..font(TEXT) }
}

/// How much of a letter is ink.
fn ink(system: &impl PlatformTextSystem, font_id: FontId, glyph_id: GlyphId) -> u64 {
    let glyph = RenderGlyphParams {
        font_id,
        glyph_id,
        font_size: px(40.),
        subpixel_variant: point(0, 0),
        scale_factor: 1.0,
        is_emoji: false,
        subpixel_rendering: false,
        dilation: 0,
    };
    let bounds = system.glyph_raster_bounds(&glyph).unwrap();
    let (_, pixels) = system.rasterize_glyph(&glyph, bounds).unwrap();
    pixels.into_iter().map(u64::from).sum()
}

#[test]
fn each_style_is_drawn_from_the_files() {
    let system = system();
    let of = |weight, style| {
        let id = system.font_id(&styled(weight, style)).unwrap();
        let glyph = system.glyph_for_char(id, 'l').unwrap();
        (id, ink(&system, id, glyph))
    };
    let (plain, plain_ink) = of(FontWeight::NORMAL, FontStyle::Normal);
    let (bold, bold_ink) = of(FontWeight::BOLD, FontStyle::Normal);
    let (italic, italic_ink) = of(FontWeight::NORMAL, FontStyle::Italic);
    let (both, both_ink) = of(FontWeight::BOLD, FontStyle::Italic);
    println!(
        "{plain:?} {plain_ink}, {bold:?} {bold_ink}, {italic:?} {italic_ink}, {both:?} {both_ink}"
    );
    assert_ne!(plain, italic);
    assert_ne!(plain_ink, italic_ink);
    if cfg!(target_os = "macos") {
        assert_ne!((plain, italic), (bold, both));
        assert!(bold_ink * 10 > plain_ink * 12, "{plain_ink} {bold_ink}");
        assert!(both_ink * 10 > italic_ink * 12, "{italic_ink} {both_ink}");
    } else {
        // GPUI has only the weight a file opens with there. Once this fails,
        // it has the others too, and docs/rust.md is to say so.
        assert_eq!((plain, italic), (bold, both));
    }
}

#[test]
fn an_icon_is_the_symbols_fonts() {
    let system = system();
    for weight in [FontWeight::NORMAL, FontWeight::BOLD] {
        let font_id = system.font_id(&styled(weight, FontStyle::Normal)).unwrap();
        let text = "a\u{f015}\u{f0a1e}";
        let layout = system.layout_line(text, px(16.), &[FontRun { len: text.len(), font_id }]);
        let runs: Vec<_> = layout.runs.iter().map(|run| (run.font_id, run.glyphs.len())).collect();
        assert_eq!(runs.len(), 2, "{runs:?}");
        assert_eq!((runs[0], runs[1].1), ((font_id, 1), 2));
        assert_eq!(
            [1, 2].map(|at| {
                let char = text.chars().nth(at).unwrap();
                system.glyph_for_char(runs[1].0, char)
            }),
            [0, 1].map(|at| layout.runs[1].glyphs.get(at).map(|glyph| glyph.id))
        );
    }
}
