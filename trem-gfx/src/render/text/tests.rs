//! The engine whole: shaping, the fonts it falls back to, and the glyphs it places.

use cosmic_text::{CacheKey, CacheKeyFlags, Weight};
use swash::scale::ScaleContext;

use super::glyphs::rasterize;
use super::shaper::Mono;
use super::system_fonts::{system_faces, SystemFallback};
use super::*;

/// TREM-Lite's desktop fonts, as its app hands them over.
const FONTS: FontConfig = FontConfig {
    faces: &[
        include_bytes!("../../../testdata/fonts/Manrope.ttf"),
        include_bytes!("../../../testdata/fonts/NotoSansTC.ttf"),
    ],
    sans: "Manrope",
    fallback: "Noto Sans TC",
    mono: None,
    weights: 200..=800,
    metrics: FontMetrics {
        ascent: 1.066,
        descent: 0.3,
        normal_ascent: 1.16,
        normal_line: 1.46,
        line_height: 1.35,
    },
    locale: "zh-TW",
};

const MIXED: [&str; 7] = [
    "最大加速度",
    "設定",
    "5⁻ 6⁺",
    "𝖬 6.4",
    "震度 ㎞",
    "（開關）｜",
    "EEW 📨",
];

fn style(weight: u16) -> TextStyle {
    TextStyle {
        size: 16.0,
        weight,
        ..TextStyle::default()
    }
}

/// Each glyph by face name, id and position, so two engines can be compared.
fn fingerprint(engine: &TextEngine, layout: &TextLayout) -> Vec<(String, u16, u32, u32)> {
    layout
        .lines
        .iter()
        .flat_map(|line| &line.glyphs)
        .map(|glyph| {
            let face = engine.shaper.fonts.db().face(glyph.font_id);
            (
                face.map(|face| face.post_script_name.clone())
                    .unwrap_or_default(),
                glyph.glyph_id,
                glyph.x.to_bits(),
                glyph.w.to_bits(),
            )
        })
        .collect()
}

#[test]
fn a_frame_rasterizes_each_glyph_once_spaces_too() {
    let mut engine = TextEngine::new(&FONTS);
    let layout = engine.layout_single("a b  c", &style(400));
    let mut quads = Vec::new();
    append_glyph_quads(
        &GlyphDraw {
            layout: &layout,
            x: 0.0,
            y: 20.0,
            scale: 2.0,
            color: [1.0; 4],
            h_align: HAlign::Left,
            v_align: VAlign::Baseline,
            subpixel: false,
            box_width: None,
        },
        &mut quads,
    );
    assert_eq!(quads.len(), 6);
    assert_eq!(
        engine.glyphs.place(&mut quads, &mut engine.shaper.fonts),
        4,
        "a, b, c and the space"
    );
    let drawn = |quads: &[GlyphQuad]| quads.iter().map(|q| q.visible).collect::<Vec<_>>();
    let first = drawn(&quads);
    assert_eq!(first, [true, false, true, false, false, true]);
    assert_eq!(
        engine.glyphs.place(&mut quads, &mut engine.shaper.fonts),
        0,
        "the next frame rasterizes nothing"
    );
    assert_eq!(drawn(&quads), first);
}

/// Text too big for the atlas to hold for long: the glyphs of the frames before make room,
/// and the frame being drawn keeps all of its own.
#[test]
fn a_full_atlas_keeps_the_glyphs_of_the_frame() {
    let mut engine = TextEngine::new(&FONTS);
    let mut rasterized = 0;
    for frame in 0..30 {
        let layout = engine.layout_single("ABCDEFGHIJKLMNOPQRSTUVWXYZ", &style(400));
        let mut quads = Vec::new();
        append_glyph_quads(
            &GlyphDraw {
                layout: &layout,
                x: 0.0,
                y: 0.0,
                // A size of its own each frame, so no glyph comes back.
                scale: 12.0 + frame as f32 * 0.1,
                color: [1.0; 4],
                h_align: HAlign::Left,
                v_align: VAlign::Top,
                subpixel: false,
                box_width: None,
            },
            &mut quads,
        );
        rasterized += engine.glyphs.place(&mut quads, &mut engine.shaper.fonts);
        assert!(quads.iter().all(|quad| quad.visible), "frame {frame}");
    }
    assert_eq!(rasterized, 30 * 26);
}

#[test]
fn the_pool_rasterizes_like_cosmic_text() {
    let mut engine = TextEngine::new(&FONTS);
    let mut keys = Vec::new();
    for weight in [400, 700] {
        for text in MIXED {
            let layout = engine.layout_single(text, &style(weight));
            for glyph in layout.lines.iter().flat_map(|line| &line.glyphs) {
                for (x, flags) in [
                    (0.0, CacheKeyFlags::empty()),
                    (0.4, CacheKeyFlags::empty()),
                    (0.0, CacheKeyFlags::FAKE_ITALIC),
                ] {
                    let (key, _, _) = CacheKey::new(
                        glyph.font_id,
                        glyph.glyph_id,
                        glyph.font_size,
                        (x, 0.0),
                        Weight(glyph.weight),
                        flags,
                    );
                    keys.push(key);
                }
            }
        }
    }
    assert!(keys.len() > 100);
    let fonts = &mut engine.shaper.fonts;
    let ours = rasterize(&keys, fonts, &mut ScaleContext::new());
    let mut theirs = cosmic_text::SwashCache::new();
    for (key, got) in &ours {
        let expected = theirs.get_image_uncached(fonts, *key);
        assert_eq!(expected.is_some(), got.is_some(), "{key:?}");
        if let (Some(expected), Some(got)) = (expected, got) {
            assert_eq!(expected.data, got.data, "{key:?}");
            let place = |p: &swash::zeno::Placement| (p.left, p.top, p.width, p.height);
            assert_eq!(place(&expected.placement), place(&got.placement), "{key:?}");
            assert_eq!(expected.content, got.content, "{key:?}");
        }
    }
}

/// The faces scanned and mapped on their own thread shape as `load_system_fonts` run in
/// place would: the same faces, in the same order, picked for the same glyphs.
#[test]
fn prefetched_system_fonts_shape_like_loading_them_in_place() {
    let mut prefetched = TextEngine::new(&FONTS);
    let db = prefetched.shaper.fonts.db_mut();
    for face in system_faces() {
        db.push_face_info(face.clone());
    }
    let mut in_place = TextEngine::new(&FONTS);
    in_place.shaper.fonts.db_mut().load_system_fonts();
    for engine in [&mut prefetched, &mut in_place] {
        engine.shaper.system = SystemFallback::exhausted();
    }
    for weight in [400, 500, 700] {
        for text in MIXED {
            let a = prefetched.layout_single(text, &style(weight));
            let b = in_place.layout_single(text, &style(weight));
            assert!(!a.lines.is_empty(), "{text}");
            assert_eq!(
                fingerprint(&prefetched, &a),
                fingerprint(&in_place, &b),
                "{text} at {weight}"
            );
        }
    }
    // Not a vacuous match: 加 and 𝖬 come from the system, not the embedded subset.
    let embedded = |name: &str| name.starts_with("Manrope") || name.starts_with("NotoSansTC");
    for text in ["加", "𝖬"] {
        let layout = prefetched.layout_single(text, &style(400));
        let faces = fingerprint(&prefetched, &layout);
        assert!(
            faces
                .iter()
                .any(|(face, id, _, _)| !embedded(face) && *id != 0),
            "{text}: {faces:?}"
        );
    }
}

/// A mono stack: the first of its names the system has, else the sans with tabular
/// figures, so columns of numbers still line up.
#[test]
fn a_mono_stack_comes_from_the_system_or_is_tabular_sans() {
    let mono = |weight| TextStyle {
        family: FontFamily::Mono,
        ..style(weight)
    };
    let nowhere = FontConfig {
        mono: Some("No Such Mono, \"Nor This One\""),
        ..FONTS
    };
    let mut engine = TextEngine::new(&nowhere);
    let ones = engine.measure("1111", &mono(400));
    let eights = engine.measure("8888", &mono(400));
    assert!(
        (ones - eights).abs() < 0.05,
        "1111 ({ones}) and 8888 ({eights})"
    );
    assert!(matches!(engine.shaper.mono, Mono::TabularSans));
    let sans = engine.measure("1111", &style(400));
    assert!((sans - ones).abs() > 0.05, "plain sans is proportional");

    // Menlo is on every Mac, DejaVu Sans Mono on most Linux desktops.
    let system = FontConfig {
        mono: Some("No Such Mono, Menlo, DejaVu Sans Mono"),
        ..FONTS
    };
    let mut engine = TextEngine::new(&system);
    let layout = engine.layout_single("0", &mono(400));
    if matches!(engine.shaper.mono, Mono::TabularSans) {
        eprintln!("neither Menlo nor DejaVu Sans Mono here: nothing to check");
        return;
    }
    let faces = fingerprint(&engine, &layout);
    assert!(
        faces[0].0.starts_with("Menlo") || faces[0].0.starts_with("DejaVuSansMono"),
        "{faces:?}"
    );
    // Sans text is not touched by it.
    let latin = engine.layout_single("A", &style(400));
    assert!(fingerprint(&engine, &latin)[0].0.starts_with("Manrope"));
}

#[test]
fn embedded_fonts_shape_weight_tabular_and_cache() {
    let mut engine = TextEngine::new(&FONTS);
    let style = TextStyle {
        size: 16.0,
        weight: 400,
        ..TextStyle::default()
    };
    let mut heavy = style.clone();
    heavy.weight = 700;
    let light = engine.measure("W", &style);
    let bold = engine.measure("W", &heavy);
    assert!(
        (light - bold).abs() > 0.05,
        "weight 400 ({light}) and 700 ({bold}) should differ"
    );

    let mixed = engine.layout_single("A花", &style);
    let faces = fingerprint(&engine, &mixed);
    assert!(faces.len() >= 2, "expected two glyphs, got {}", faces.len());
    assert!(
        faces[0].0.starts_with("Manrope"),
        "Latin should come from Manrope"
    );
    assert!(
        faces[1].0.starts_with("NotoSansTC"),
        "花 should come from Noto Sans TC"
    );

    let mut tabular = style.clone();
    tabular.tabular = true;
    let ones = engine.measure("1111", &tabular);
    let eights = engine.measure("8888", &tabular);
    assert!(
        (ones - eights).abs() < 0.05,
        "tabular 1111 ({ones}) and 8888 ({eights})"
    );

    let mut spaced = style.clone();
    spaced.letter_spacing = 2.0;
    let plain = engine.measure("AA", &style);
    let tracked = engine.measure("AA", &spaced);
    assert!(tracked > plain + 1.0, "letter-spacing {plain} -> {tracked}");

    let long = "WWWWWWWWWWWWWWWWWWWW";
    let full = engine.measure(long, &style);
    let cut = engine.layout_truncate(long, 40.0, &style);
    assert!(cut.truncated);
    assert!(cut.width <= 40.5, "truncated width {}", cut.width);
    assert!(cut.width < full);
    let short = engine.layout_truncate("A", 200.0, &style);
    assert!(!short.truncated);

    let again = engine.layout_single("A", &style);
    let cached = engine.layout_single("A", &style);
    assert!(Arc::ptr_eq(&again, &cached));
    let mut moved = style.clone();
    moved.h_align = HAlign::Right;
    let same = engine.layout_single("A", &moved);
    assert!(Arc::ptr_eq(&again, &same));
}
