//! A document's fonts. Most are in the file; the fourteen that every reader of
//! PDF has are in this program; and what a file only names is asked of the
//! app.

use std::sync::Arc;

use hayro::hayro_interpret::FontResolverFn;
use hayro::hayro_interpret::font::{FallbackFontQuery, FontData, FontQuery};
use hayro::hayro_interpret::hayro_cmap::CidFamily;
use overterm_typefaces::{Asked, Font, Script, Style, Wanted};

pub(crate) fn resolver(asked: Asked) -> FontResolverFn {
    Arc::new(move |query| match query {
        FontQuery::Standard(font) => Some(font.get_font_data()),
        FontQuery::Fallback(lacks) => {
            let Some(Font { face, bytes }) = asked_for(lacks).find_map(|one| asked.find(one))
            else {
                return Some(lacks.pick_standard_font().get_font_data());
            };
            Some((bytes as FontData, face.index))
        }
    })
}

/// The font by its name, and for a script that few have any other that can
/// write it: what stands in for the rest has no such letters.
fn asked_for(lacks: &FallbackFontQuery) -> impl Iterator<Item = Wanted> {
    let names = [&lacks.post_script_name, &lacks.font_name, &lacks.font_family];
    let mut names: Vec<String> = names.into_iter().flatten().cloned().collect();
    names.dedup();
    let weight = lacks.font_weight.clamp(1, 1000);
    let weight = if lacks.is_bold { weight.max(700) } else { weight };
    let style = if lacks.is_italic { Style::Italic } else { Style::Upright };
    let script = lacks.character_collection.as_ref().and_then(|letters| {
        Some(match letters.family {
            CidFamily::AdobeJapan1 => Script::Japanese,
            CidFamily::AdobeGB1 => Script::Simplified,
            CidFamily::AdobeCNS1 => Script::Traditional,
            CidFamily::AdobeKorea1 => Script::Korean,
            _ => return None,
        })
    });
    let is_serif = lacks.is_serif;
    let called = (!names.is_empty()).then_some(Wanted::Called { names, weight, style });
    called.into_iter().chain(script.map(|script| Wanted::Script { script, is_serif, weight }))
}
