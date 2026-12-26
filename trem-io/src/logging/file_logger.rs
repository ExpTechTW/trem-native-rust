//! 寫日誌檔的 logger：一行寫進哪個小時的檔。

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

use chrono::{DateTime, Datelike, Local, Timelike};
use log::{Log, Metadata, Record};

use super::{format_line, LogConfig};

struct Sink {
    /// 目前開著的檔案與它對應的小時鍵（YYYYMMDDHH）
    open: Option<(i64, File)>,
    root: PathBuf,
}

impl Sink {
    /// 取得這個時間點該寫的檔案，跨小時就換一個。
    fn file_for(&mut self, at: &DateTime<Local>) -> Option<&mut File> {
        let key = at.year() as i64 * 1_000_000
            + at.month() as i64 * 10_000
            + at.day() as i64 * 100
            + at.hour() as i64;

        if self.open.as_ref().is_none_or(|(k, _)| *k != key) {
            let dir = self
                .root
                .join(format!("{:04}", at.year()))
                .join(format!("{:02}", at.month()))
                .join(format!("{:02}", at.day()));
            fs::create_dir_all(&dir).ok()?;
            let file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join(format!("{:02}.log", at.hour())))
                .ok()?;
            self.open = Some((key, file));
        }
        self.open.as_mut().map(|(_, f)| f)
    }
}

pub struct FileLogger {
    sink: Mutex<Sink>,
    config: LogConfig,
}

impl FileLogger {
    pub fn new(root: PathBuf, config: LogConfig) -> Self {
        Self {
            sink: Mutex::new(Sink { open: None, root }),
            config,
        }
    }
}

impl Log for FileLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        self.config.enabled(metadata)
    }

    /// 寫進哪個檔看的是寫的當下，跨小時邊界時晚到幾毫秒的行不會把上一小時的檔再開回來。
    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format_line(&self.config, &Local::now(), record);
        if self.config.stderr {
            eprint!("{line}");
        }
        if let Ok(mut sink) = self.sink.lock() {
            if let Some(file) = sink.file_for(&Local::now()) {
                let _ = file.write_all(line.as_bytes());
            }
        }
    }

    fn flush(&self) {
        if let Ok(mut sink) = self.sink.lock() {
            if let Some((_, f)) = sink.open.as_mut() {
                let _ = f.flush();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn a_new_hour_opens_a_new_file() {
        let tmp = std::env::temp_dir().join(format!("trem-lite-log-path-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let mut sink = Sink {
            open: None,
            root: tmp.clone(),
        };

        let at = Local.with_ymd_and_hms(2026, 7, 29, 9, 30, 0).unwrap();
        assert!(sink.file_for(&at).is_some());
        assert!(
            tmp.join("2026/07/29/09.log").exists(),
            "路徑要是 YYYY/MM/DD/HH.log"
        );

        let next = Local.with_ymd_and_hms(2026, 7, 29, 10, 0, 0).unwrap();
        assert!(sink.file_for(&next).is_some());
        assert!(tmp.join("2026/07/29/10.log").exists());

        let _ = fs::remove_dir_all(&tmp);
    }
}
