//! The system's fonts, for what the app's own lack.

use std::collections::HashSet;
use std::sync::{Once, OnceLock};

use cosmic_text::fontdb::{Database, FaceInfo, Source};
use cosmic_text::{Fallback, FontSystem};
use unicode_script::Script;

use super::LOG;

/// One file at a time, smallest useful face first. Stop once nothing is missing.
/// macOS keeps PingFang among its downloadable assets with no stable path, so Han
/// the embedded subset lacks falls through to the directory scan below, which
/// finds it with all its weights.
const SYSTEM_FONTS: &[&str] = &[
    "/System/Library/Fonts/Apple Symbols.ttf",
    r"C:\Windows\Fonts\seguisym.ttf",
    r"C:\Windows\Fonts\msjh.ttc",
    r"C:\Windows\Fonts\msjhbd.ttc",
    r"C:\Windows\Fonts\segoeui.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
];

/// Every face in the system font directories. The scan reads hundreds of files (about 50 ms
/// on macOS, more on a crowded Windows), and the embedded Noto subset lacks characters the
/// UI draws from its first frame, so it starts with the engine, on its own thread.
static SYSTEM_FACES: OnceLock<Vec<FaceInfo>> = OnceLock::new();

fn scan_system_fonts() -> Vec<FaceInfo> {
    let mut db = Database::new();
    db.load_system_fonts();
    // cosmic-text maps every font it opens (`FontSystem::get_font`), but matching a new
    // weight reads every face's weight axis, and an unmapped face opens and maps its file
    // each time: ~20 ms a weight with the system fonts loaded. Mapped once here instead,
    // one mapping a file, the same bytes either way.
    let ids: Vec<_> = db.faces().map(|face| face.id).collect();
    let mut mapped = HashSet::new();
    for id in ids {
        let path = match db.face(id).map(|face| &face.source) {
            Some(Source::File(path)) => path.clone(),
            _ => continue,
        };
        if mapped.insert(path) {
            // SAFETY: as in cosmic-text's `get_font`: a font file rewritten while mapped
            // could fault. These are the system and user font directories.
            unsafe {
                db.make_shared_face_data(id);
            }
        }
    }
    db.faces().cloned().collect()
}

pub fn prefetch_system_fonts() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let spawned = std::thread::Builder::new()
            .name("trem-fonts".to_string())
            .spawn(|| {
                SYSTEM_FACES.get_or_init(scan_system_fonts);
            });
        if let Err(err) = spawned {
            log::debug!(target: LOG, "無法在背景掃描系統字型：{err}");
        }
    });
}

/// Waits for the scan if it is still running, or runs it here if it never started.
pub fn system_faces() -> &'static [FaceInfo] {
    SYSTEM_FACES.get_or_init(scan_system_fonts)
}

/// The system's fonts added to a database as glyphs turn out to be missing: one file at a
/// time, then everything there is.
#[derive(Default)]
pub struct SystemFallback {
    /// How many of [`SYSTEM_FONTS`] were tried.
    tried: usize,
    scanned: bool,
}

impl SystemFallback {
    /// Adds the next fonts; false when there are none left.
    pub fn load_next(&mut self, fonts: &mut FontSystem) -> bool {
        while let Some(path) = SYSTEM_FONTS.get(self.tried) {
            self.tried += 1;
            if !std::path::Path::new(path).is_file() {
                continue;
            }
            match fonts.db_mut().load_font_file(path) {
                Ok(()) => {
                    log::info!(target: LOG, "嵌入字型缺字，載入系統字型：{path}");
                    return true;
                }
                Err(err) => log::debug!(target: LOG, "無法載入系統字型 {path}：{err}"),
            }
        }
        if self.scanned {
            return false;
        }
        self.scanned = true;
        log::info!(target: LOG, "嵌入字型仍缺字，改用系統字型目錄");
        // What `load_system_fonts` would add, in its order, without the wait.
        let db = fonts.db_mut();
        for face in system_faces() {
            db.push_face_info(face.clone());
        }
        true
    }

    /// As if every font there is had been added.
    #[cfg(test)]
    pub fn exhausted() -> Self {
        Self {
            tried: SYSTEM_FONTS.len(),
            scanned: true,
        }
    }
}

/// The families cosmic-text tries for a glyph the sans lacks, in this order.
pub struct StackFallback {
    common: Vec<&'static str>,
    han: Vec<&'static str>,
}

impl StackFallback {
    pub fn new(fallback: &'static str) -> Self {
        Self {
            common: vec![
                fallback,
                "Apple Symbols",
                ".SF NS",
                "Arial Unicode MS",
                "Segoe UI Symbol",
                "Segoe UI",
                "DejaVu Sans",
            ],
            han: vec![
                fallback,
                "PingFang TC",
                "PingFang HK",
                "PingFang SC",
                "Heiti TC",
                "STHeiti",
                "Hiragino Sans GB",
                "Arial Unicode MS",
                "Microsoft JhengHei",
                "Microsoft YaHei",
                "Noto Sans CJK TC",
                "Noto Sans CJK SC",
                "Source Han Sans TC",
            ],
        }
    }
}

impl Fallback for StackFallback {
    fn common_fallback(&self) -> &[&'static str] {
        &self.common
    }

    fn forbidden_fallback(&self) -> &[&'static str] {
        &[".LastResort"]
    }

    fn script_fallback(&self, script: Script, _locale: &str) -> &[&'static str] {
        match script {
            Script::Han
            | Script::Bopomofo
            | Script::Hiragana
            | Script::Katakana
            | Script::Hangul => &self.han,
            _ => &[],
        }
    }
}
