//! Starting at login.

use auto_launch::{AutoLaunch, AutoLaunchBuilder};

/// The login item: under what name, and what it passes the app.
#[derive(Clone, Copy, Debug)]
pub struct AutostartConfig {
    pub name: &'static str,
    pub args: &'static [&'static str],
}

fn auto_launch(config: &AutostartConfig) -> Result<AutoLaunch, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let path = exe.to_string_lossy().into_owned();
    let mut builder = AutoLaunchBuilder::new();
    builder
        .set_app_name(config.name)
        .set_app_path(&path)
        .set_args(config.args);
    #[cfg(target_os = "macos")]
    builder.set_use_launch_agent(true);
    builder.build().map_err(|e| e.to_string())
}

pub fn set_autostart(config: &AutostartConfig, on: bool) -> Result<(), String> {
    let launch = auto_launch(config)?;
    if on {
        launch.enable().map_err(|e| e.to_string())
    } else if launch.is_enabled().unwrap_or(false) {
        launch.disable().map_err(|e| e.to_string())
    } else {
        Ok(())
    }
}

/// Keep the login item aligned with the setting. Rewritten on every launch while enabled:
/// the item records the path the app ran from. A failure must not block monitoring.
pub fn sync_autostart(config: &AutostartConfig, on: bool) {
    if let Err(err) = set_autostart(config, on) {
        log::debug!(target: "app", "開機啟動同步失敗：{err}");
    }
}
