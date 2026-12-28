//! Bundled Japanese font, used for characters the interface fonts lack.
//! Shared by aurora-wm and aurora-files.

use rusttype::{Font, Point, PositionedGlyph, Scale};
use std::sync::OnceLock;

pub fn font() -> &'static Font<'static> {
    static FONT: OnceLock<Font<'static>> = OnceLock::new();
    FONT.get_or_init(|| {
        Font::try_from_bytes(include_bytes!("../fonts/NotoSansJP-Regular.otf")).expect("bundled Japanese font")
    })
}

/// Height per em: rusttype scales by height, so equal em sizes need this ratio.
fn height_per_em(font: &Font<'static>) -> f32 {
    let metrics = font.v_metrics_unscaled();
    (metrics.ascent - metrics.descent) / f32::from(font.units_per_em())
}

/// The font and scale that can draw `ch`: the given ones, or the Japanese
/// font at the same em size.
pub fn font_for<'a>(font: &'a Font<'static>, ch: char, scale: Scale) -> (&'a Font<'static>, Scale) {
    if ch.is_ascii() || font.glyph(ch).id().0 != 0 {
        return (font, scale);
    }
    let japanese = self::font();
    if japanese.glyph(ch).id().0 == 0 {
        return (font, scale);
    }
    let ratio = height_per_em(japanese) / height_per_em(font);
    (japanese, Scale { x: scale.x * ratio, y: scale.y * ratio })
}

#[allow(dead_code)] // aurora-wm only
pub fn advance(font: &Font<'static>, ch: char, scale: Scale) -> f32 {
    let (font, scale) = font_for(font, ch, scale);
    font.glyph(ch).scaled(scale).h_metrics().advance_width
}

/// `Font::layout` with the Japanese fallback; one glyph per character.
pub fn layout<'a>(
    font: &'a Font<'static>,
    text: &'a str,
    scale: Scale,
    start: Point<f32>,
) -> impl Iterator<Item = PositionedGlyph<'static>> + 'a {
    let mut x = start.x;
    let mut last = None;
    text.chars().map(move |ch| {
        let (used, used_scale) = font_for(font, ch, scale);
        let glyph = used.glyph(ch).scaled(used_scale);
        if std::ptr::eq(used, font) {
            if let Some(last) = last.replace(glyph.id()) {
                x += font.pair_kerning(scale, last, glyph.id());
            }
        } else {
            last = None;
        }
        let at = rusttype::point(x, start.y);
        x += glyph.h_metrics().advance_width;
        glyph.positioned(at)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn japanese_text_has_glyphs_and_latin_layout_is_unchanged() {
        let latin = Font::try_from_bytes(include_bytes!("../fonts/NotoSans-Regular.ttf") as &[u8]).unwrap();
        let scale = Scale::uniform(16.0);
        let origin = rusttype::point(0.0, 0.0);
        for ch in "日本語テストひらがなカタカナ漢字、。「」ー".chars() {
            let (used, _) = font_for(&latin, ch, scale);
            assert_ne!(used.glyph(ch).id().0, 0, "{ch}");
        }
        let japanese: Vec<_> = layout(&latin, "日本", scale, origin).collect();
        assert!(japanese.iter().all(|glyph| glyph.pixel_bounding_box().is_some()));
        assert!((japanese[1].position().x - 16.0 / height_per_em(&latin)).abs() < 0.1);
        let ends = |glyphs: Vec<PositionedGlyph>| glyphs.iter().map(|g| (g.id(), g.position().x)).collect::<Vec<_>>();
        let text = "AVATAR Files, 42";
        assert_eq!(ends(layout(&latin, text, scale, origin).collect()), ends(latin.layout(text, scale, origin).collect()));
    }
}
