//! 瀏覽器版：同樣格式的行寫到 console，等級規則相同。網頁沒有檔案，也就沒有歸檔。

use chrono::Local;
use log::{Level, Log, Metadata, Record};

use super::{format_line, LogConfig};

struct ConsoleLogger {
    config: LogConfig,
}

impl Log for ConsoleLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        self.config.enabled(metadata)
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format_line(&self.config, &Local::now(), record);
        let text = wasm_bindgen::JsValue::from_str(line.trim_end());
        match record.level() {
            Level::Error => web_sys::console::error_1(&text),
            Level::Warn => web_sys::console::warn_1(&text),
            _ => web_sys::console::log_1(&text),
        }
    }

    fn flush(&self) {}
}

pub fn init(config: LogConfig) {
    let max = config.max_level();
    let logger: &'static ConsoleLogger = Box::leak(Box::new(ConsoleLogger { config }));
    if log::set_logger(logger).is_ok() {
        log::set_max_level(max);
    }
    console_error_panic_hook::set_once();
}
