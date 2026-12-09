mod app;
mod config;
mod db;
mod i18n;
mod serve;
mod watcher;

fn main() -> cosmic::iced::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--daemon") => {
            if let Err(e) = watcher::run() {
                eprintln!("{e}");
                std::process::exit(1);
            }
            unreachable!("watcher 事件循环不会正常退出");
        }
        Some("--count") => {
            match db::Db::open_default() {
                Ok(d) => println!("{}", d.count()),
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
            std::process::exit(0);
        }
        Some("--clear") => {
            match db::Db::open_default().map(|mut d| d.wipe()) {
                Ok(true) => println!("历史已清空"),
                Ok(false) => {
                    eprintln!("清空失败");
                    std::process::exit(1);
                }
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
            std::process::exit(0);
        }
        Some("--retain") => {
            let days: u32 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(7);
            match db::Db::open_default().map(|mut d| d.retain(days)) {
                Ok(true) => println!("已保留最近 {days} 天"),
                Ok(false) => {
                    eprintln!("清理失败");
                    std::process::exit(1);
                }
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
            std::process::exit(0);
        }
        Some("--serve") => {
            let id: i64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(0);
            if let Err(e) = serve::run(id) {
                eprintln!("{e}");
                std::process::exit(1);
            }
            std::process::exit(0);
        }
        Some("--import-cliphist") => {
            let skip: Vec<String> = args.iter().skip(1).cloned().collect();
            let result = db::Db::open_default().and_then(|mut d| d.import_cliphist(&skip));
            match result {
                Ok((imported, total)) => println!("导入完成：{imported}/{total} 条"),
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
            std::process::exit(0);
        }
        _ => {}
    }
    let settings = cosmic::app::Settings::default()
        .size(cosmic::iced::Size::new(560.0, 640.0))
        .size_limits(
            cosmic::iced::Limits::NONE
                .min_width(380.0)
                .min_height(320.0),
        );
    cosmic::app::run_single_instance::<app::AppModel>(settings, app::Flags)
}
