use std::path::PathBuf;

use crate::i18n::Lang;

// 0 表示永久：不做条数裁剪。
pub const MAX_ENTRIES_OPTIONS: [i64; 5] = [0, 100, 200, 500, 1000];
pub const RETAIN_DAYS_OPTIONS: [u32; 4] = [0, 7, 30, 90];
pub const TRASH_DAYS_OPTIONS: [u32; 3] = [7, 30, 90];

#[derive(Clone, Copy, PartialEq)]
pub struct Config {
    pub max_entries: i64,
    pub retain_days: u32,
    pub trash: bool,
    pub trash_days: u32,
    pub lang: Lang,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            max_entries: 500,
            retain_days: 0,
            trash: true,
            trash_days: 30,
            lang: Lang::ZhCn,
        }
    }
}

fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("cosmic-clipboard")
}

fn private_marker() -> PathBuf {
    std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join(".cache/cosmic-clipboard/private"))
        .unwrap_or_else(|| PathBuf::from(".cache/cosmic-clipboard/private"))
}

pub fn load() -> Config {
    let mut config = Config::default();
    let Ok(text) = std::fs::read_to_string(config_dir().join("settings.conf")) else {
        return config;
    };
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "max_entries" => {
                if let Ok(v) = value.trim().parse() {
                    config.max_entries = v;
                }
            }
            "retain_days" => {
                if let Ok(v) = value.trim().parse() {
                    config.retain_days = v;
                }
            }
            "trash" => config.trash = matches!(value.trim(), "1" | "true" | "on"),
            "trash_days" => {
                if let Ok(v) = value.trim().parse() {
                    config.trash_days = v;
                }
            }
            "lang" => config.lang = Lang::from_code(value),
            _ => {}
        }
    }
    config
}

pub fn save(config: &Config) -> Result<(), String> {
    let dir = config_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(
        dir.join("settings.conf"),
        format!(
            "max_entries = {}\nretain_days = {}\ntrash = {}\ntrash_days = {}\nlang = {}\n",
            config.max_entries,
            config.retain_days,
            if config.trash { 1 } else { 0 },
            config.trash_days,
            config.lang.code()
        ),
    )
    .map_err(|e| e.to_string())
}

// clipctl private on/off 用的也是这个标记文件，GUI 切换时保持一致。
pub fn private_mode() -> bool {
    private_marker().exists()
}

pub fn set_private(on: bool) -> Result<(), String> {
    let path = private_marker();
    if !on {
        return match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        };
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, "").map_err(|e| e.to_string())
}
