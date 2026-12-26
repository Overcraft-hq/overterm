//! What the system's own text drawing makes of the fonts.

use gpui::{
    Font, FontFallbacks, FontId, FontRun, FontStyle, FontWeight, GlyphId, PlatformTextSystem,
    RenderGlyphParams, font, point, px,
};
use overterm_fonts::{SYMBOLS, TEXT, register};
use std::sync::Arc;

#[cfg(target_os = "macos")]
fn system() -> Arc<dyn PlatformTextSystem> {
    let system = Arc::new(gpui_platform_apple::AppleTextSystem::new());
    register(|fonts| system.add_fonts(fonts)).unwrap();
    system
}

#[cfg(windows)]
fn system() -> Arc<dyn PlatformTextSystem> {
    use gpui::Platform as _;
    let system = gpui_platform_windows::WindowsPlatform::new(false).unwrap().text_system();
    register(|fonts| system.add_fonts(fonts)).unwrap();
    system
}

#[cfg(target_os = "linux")]
fn system() -> Arc<dyn PlatformTextSystem> {
    let system = Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new_without_system_fonts("none"));
    register(|fonts| system.add_fonts(fonts)).unwrap();
    system
}

fn styled(weight: FontWeight, style: FontStyle) -> Font {
    let fallbacks = Some(FontFallbacks::from_fonts(vec![TEXT.into(), SYMBOLS.into()]));
    Font { weight, style, fallbacks, ..font(TEXT) }
}

/// How much of a letter is ink.
fn ink(system: &dyn PlatformTextSystem, font_id: FontId, glyph_id: GlyphId) -> u64 {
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
    // As a line is drawn: the font asked for may not be the one it is shaped
    // with.
    let of = |weight, style| {
        let font_id = system.font_id(&styled(weight, style)).unwrap();
        let layout = system.layout_line("l", px(40.), &[FontRun { len: 1, font_id }]);
        let run = &layout.runs[0];
        assert_eq!(run.font_id, font_id, "{weight:?} {style:?}");
        (font_id, ink(&*system, font_id, run.glyphs.first().unwrap().id))
    };
    let (plain, plain_ink) = of(FontWeight::NORMAL, FontStyle::Normal);
    let (bold, bold_ink) = of(FontWeight::BOLD, FontStyle::Normal);
    let (italic, italic_ink) = of(FontWeight::NORMAL, FontStyle::Italic);
    let (both, both_ink) = of(FontWeight::BOLD, FontStyle::Italic);
    println!("{plain_ink}, bold {bold_ink}, italic {italic_ink}, both {both_ink}");
    let fonts = [plain, bold, italic, both];
    assert!((1..4).all(|at| !fonts[..at].contains(&fonts[at])), "{fonts:?}");
    assert_ne!(plain_ink, italic_ink);
    assert!(bold_ink * 10 > plain_ink * 12, "{plain_ink} {bold_ink}");
    assert!(both_ink * 10 > italic_ink * 12, "{italic_ink} {both_ink}");
}

#[test]
fn an_icon_is_the_symbols_fonts() {
    let system = system();
    for weight in [FontWeight::NORMAL, FontWeight::BOLD] {
        let font_id = system.font_id(&styled(weight, FontStyle::Normal)).unwrap();
        let text = "a\u{f015}\u{f0a1e}";
        let runs = if cfg!(windows) {
            // By a run of its own, as the terminal has it there.
            let symbols = system.font_id(&font(SYMBOLS)).unwrap();
            vec![FontRun { len: 1, font_id }, FontRun { len: text.len() - 1, font_id: symbols }]
        } else {
            vec![FontRun { len: text.len(), font_id }]
        };
        let layout = system.layout_line(text, px(16.), &runs);
        let runs: Vec<_> = layout.runs.iter().map(|run| (run.font_id, run.glyphs.len())).collect();
        assert_eq!(runs.len(), 2, "{runs:?}");
        assert_eq!((runs[0], runs[1].1), ((font_id, 1), 2));
        // The places of the two in that file.
        let glyphs = [0, 1].map(|at| layout.runs[1].glyphs.get(at).unwrap().id);
        assert_eq!(glyphs, [GlyphId(2332), GlyphId(6106)]);
        assert!(glyphs.iter().all(|glyph| ink(&*system, runs[1].0, *glyph) > 0));
    }
}

/// Why an icon is found by the system's search there, which another font may
/// answer first. Once this fails, `Inks` can ask for the symbols by name on
/// Linux as it does on Windows, and docs/rust.md is to say so.
#[cfg(target_os = "linux")]
#[test]
fn gpui_takes_no_font_without_an_m() {
    let system = system();
    assert!(system.font_id(&font(TEXT)).is_ok());
    assert!(system.font_id(&font(SYMBOLS)).is_err());
}
