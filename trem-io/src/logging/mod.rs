//! 檔案日誌：`{dir}/YYYY/MM/DD/HH.log`，格式、歸檔與壓縮照 trem-monitor。
//!
//! 每行 `[HH:MM:SS.mmm][LEVEL][target]: 訊息`——到毫秒，因為連線、問候、交接與
//! 一則預警的收到、發布、播音常在同一秒內接連發生。每小時換一個檔，開檔控制代碼留到跨小時
//! 才換，不必每行開關檔案。已經過去的小時壓成 `.log.gz`，超過 7 天的日期目錄整個
//! 刪掉；啟動時做一次，之後每小時再做——這個 app 會連續跑好幾天不重啟，只在啟動
//! 時整理等於沒整理。
//!
//! 用標準的 `log` 門面（`log::info!` 等），writer 自己寫，格式與 Tauri 版相同；
//! 自訂 target 沿用它前端的模組名（`sse`、`eew`…）。瀏覽器版沒有檔案系統，同樣的
//! 格式與等級規則寫到開發者工具的 console。
//!
//! 寫入的等級與 target 的寫法由 [`LogConfig`] 決定：本程式（`own_crates` 的模組與自訂
//! target）一個等級，相依套件一個等級。TREM-Lite 是 DEBUG 與 INFO。

#[cfg(not(target_arch = "wasm32"))]
mod archive;
#[cfg(target_arch = "wasm32")]
mod console;
#[cfg(not(target_arch = "wasm32"))]
mod file_logger;

use std::path::PathBuf;

use chrono::{DateTime, Local, Timelike};
use log::{LevelFilter, Metadata, Record};

#[cfg(target_arch = "wasm32")]
pub use console::init;

/// What a program's log keeps, and how it names where each line came from.
#[derive(Clone, Debug)]
pub struct LogConfig {
    /// The files' root: `{dir}/YYYY/MM/DD/HH.log`. Without one the desktop keeps no log at
    /// all; a browser writes to its console either way.
    pub dir: Option<PathBuf>,
    /// The crates that are the program, spelled as `CARGO_CRATE_NAME` spells them. Their
    /// modules are kept from `own_level`, and their targets lose the crate's name:
    /// `trem_lite_native::render::text` is written `render::text`, the crate itself `app`.
    /// A custom target with no `::` (`log::info!(target: "sse", …)`) is the program's too.
    /// A library the app uses belongs here: left out, its debug lines are dropped and its
    /// targets come out whole.
    pub own_crates: &'static [&'static str],
    /// How much of the program's own lines is kept.
    pub own_level: LevelFilter,
    /// How much of its dependencies' lines is kept.
    pub other_level: LevelFilter,
    /// Every target as it is, crate name and all.
    pub full_targets: bool,
    /// Each line to stderr as well.
    pub stderr: bool,
}

impl LogConfig {
    /// 本程式的模組路徑去掉 crate 名；自訂 target（`log::info!(target: "app", …)`）照舊。
    pub fn short_target<'a>(&self, target: &'a str) -> &'a str {
        if self.full_targets {
            return target;
        }
        for krate in self.own_crates {
            match target.strip_prefix(krate) {
                Some("") => return "app",
                Some(rest) => return rest.trim_start_matches("::"),
                None => {}
            }
        }
        target
    }

    /// 本程式的 target：`own_crates` 的模組，或沒有 `::` 的自訂 target。
    pub fn is_ours(&self, target: &str) -> bool {
        self.own_crates
            .iter()
            .any(|krate| target.starts_with(krate))
            || !target.contains("::")
    }

    /// Whether a line is kept.
    pub fn enabled(&self, metadata: &Metadata) -> bool {
        let max = if self.is_ours(metadata.target()) {
            self.own_level
        } else {
            self.other_level
        };
        metadata.level() <= max
    }

    /// The finest level either side keeps, for `log::set_max_level`.
    fn max_level(&self) -> LevelFilter {
        self.own_level.max(self.other_level)
    }
}

/// 一行：`[HH:MM:SS.mmm][LEVEL][target]: 訊息`，含換行。
fn format_line(config: &LogConfig, at: &DateTime<Local>, record: &Record) -> String {
    format!(
        "[{:02}:{:02}:{:02}.{:03}][{}][{}]: {}\n",
        at.hour(),
        at.minute(),
        at.second(),
        at.timestamp_subsec_millis().min(999),
        record.level(),
        config.short_target(record.target()),
        record.args(),
    )
}

/// 掛上檔案日誌與 panic 記錄，並開始定期整理。在 setup 一開始呼叫：
/// 在它之前的 `log::…!` 不會留下任何東西。
#[cfg(not(target_arch = "wasm32"))]
pub fn init(config: LogConfig) {
    let Some(root) = config.dir.clone() else {
        return;
    };
    if std::fs::create_dir_all(&root).is_err() {
        return;
    }

    let max = config.max_level();
    let logger = file_logger::FileLogger::new(root.clone(), config);
    match log::set_boxed_logger(Box::new(logger)) {
        Ok(()) => log::set_max_level(max),
        Err(e) => eprintln!(
            "日誌：已經有別的 logger，Rust 的日誌不會寫進 {}：{e}",
            root.display()
        ),
    }

    log_panics();
    archive::spawn_prune(root);
}

/// panic 印到 stderr 就沒了：release 版沒有終端機，Windows 更是連 stderr 都沒有。
#[cfg(not(target_arch = "wasm32"))]
fn log_panics() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        log::error!(
            target: "panic",
            "執行緒 {} panic：{info}\n{}",
            thread.name().unwrap_or("<unnamed>"),
            std::backtrace::Backtrace::force_capture()
        );
        default_hook(info);
    }));
}

/// 用系統檔案總管開啟日誌資料夾。
#[cfg(not(target_arch = "wasm32"))]
pub fn open(dir: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("建立 {} 失敗：{e}", dir.display()))?;
    log::info!(target: "logging", "開啟日誌資料夾 {}", dir.display());
    crate::paths::open_path(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use log::Level;

    #[test]
    fn a_line_is_trem_monitors_format() {
        let at = Local.with_ymd_and_hms(2026, 9, 29, 3, 5, 9).unwrap()
            + chrono::Duration::milliseconds(42);
        let config = LogConfig {
            dir: None,
            own_crates: &["trem_io"],
            own_level: LevelFilter::Debug,
            other_level: LevelFilter::Info,
            full_targets: false,
            stderr: false,
        };
        let line = |target, level, message| {
            let mut record = Record::builder();
            record.target(target).level(level);
            format_line(&config, &at, &record.args(message).build())
        };
        assert_eq!(
            line("sse", Level::Info, format_args!("trem 已連線")),
            "[03:05:09.042][INFO][sse]: trem 已連線\n"
        );
        assert_eq!(
            line("trem_io::net::http", Level::Warn, format_args!("x")),
            "[03:05:09.042][WARN][net::http]: x\n"
        );
    }
}
