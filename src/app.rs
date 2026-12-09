use cosmic::app::{Core, Task};
use cosmic::iced::{self, Subscription};
use cosmic::prelude::*;
use cosmic::widget;
use cosmic::ApplicationExt;

pub struct Flags;

impl cosmic::app::CosmicFlags for Flags {
    type SubCommand = String;
    type Args = Vec<String>;
}

struct Entry {
    id: i64,
    preview: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    List,
    Cleanup,
}

pub struct AppModel {
    core: Core,
    query: String,
    entries: Vec<Entry>,
    hovered: Option<usize>,
    mode: Mode,
    input_id: widget::Id,
    window_id: Option<iced::window::Id>,
}

#[derive(Clone, Debug)]
pub enum Message {
    WindowEvent(iced::window::Id, iced::window::Event),
    Keyboard(iced::keyboard::Event),
    Query(String),
    Submit,
    Paste(i64),
    Hover(Option<usize>),
    OpenCleanup,
    CancelCleanup,
    WipeAll,
    Retain(u32),
}

fn load_entries() -> Vec<Entry> {
    crate::db::Db::open_default()
        .map(|db| {
            db.list_recent(500)
                .into_iter()
                .map(|e| Entry {
                    id: e.id,
                    preview: e.preview,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn paste_entry(id: i64) {
    let Some((mime, bytes)) = crate::db::Db::open_default()
        .ok()
        .and_then(|db| db.content(id))
    else {
        return;
    };
    let path = std::env::temp_dir().join(format!(
        "cosmic-clipboard-{}-{}.bin",
        std::process::id(),
        id
    ));
    if std::fs::write(&path, &bytes).is_err() {
        return;
    }
    // Detached: our window dies first, focus returns, then Ctrl+V is injected.
    let script = format!(
        "wl-copy --type {mime} < {p} && rm -f {p} && sleep 0.5 && ydotool key -d 60 29:1 47:1 47:0 29:0",
        p = path.display()
    );
    let _ = std::process::Command::new("sh")
        .arg("-c")
        .arg(script)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

impl cosmic::Application for AppModel {
    type Executor = cosmic::executor::Default;
    type Flags = Flags;
    type Message = Message;
    const APP_ID: &'static str = "io.github.bym.CosmicClipboard";

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, _flags: Self::Flags) -> (Self, Task<Self::Message>) {
        let mut app = AppModel {
            core,
            query: String::new(),
            entries: load_entries(),
            hovered: None,
            mode: Mode::List,
            input_id: widget::Id::unique(),
            window_id: None,
        };
        app.set_header_title("剪切板历史".to_string());
        let focus = widget::text_input::focus(app.input_id.clone());
        (app, focus)
    }

    fn update(&mut self, message: Self::Message) -> Task<Self::Message> {
        match message {
            Message::WindowEvent(id, event) => {
                self.window_id = Some(id);
                if event == iced::window::Event::Focused {
                    self.entries = load_entries();
                    self.hovered = None;
                    return widget::text_input::focus(self.input_id.clone());
                }
                if event == iced::window::Event::Closed {
                    std::process::exit(0);
                }
            }
            Message::Keyboard(iced::keyboard::Event::KeyPressed { key, .. }) => {
                if matches!(
                    key,
                    iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape)
                ) {
                    if self.mode == Mode::Cleanup {
                        self.mode = Mode::List;
                    } else {
                        std::process::exit(0);
                    }
                }
            }
            Message::Keyboard(_) => {}
            Message::Query(q) => {
                self.query = q;
                self.hovered = None;
            }
            Message::Submit => {
                if let Some((_, entry)) = self.filtered().next() {
                    paste_entry(entry.id);
                    std::process::exit(0);
                }
            }
            Message::Paste(id) => {
                paste_entry(id);
                std::process::exit(0);
            }
            Message::Hover(hovered) => self.hovered = hovered,
            Message::OpenCleanup => self.mode = Mode::Cleanup,
            Message::CancelCleanup => self.mode = Mode::List,
            Message::WipeAll => {
                if let Ok(mut db) = crate::db::Db::open_default() {
                    db.wipe();
                }
                self.entries = load_entries();
                self.mode = Mode::List;
            }
            Message::Retain(days) => {
                if let Ok(mut db) = crate::db::Db::open_default() {
                    db.retain(days);
                }
                self.entries = load_entries();
                self.mode = Mode::List;
            }
        }
        Task::none()
    }

    fn subscription(&self) -> Subscription<Self::Message> {
        Subscription::batch(vec![
            iced::window::events().map(|(id, event)| Message::WindowEvent(id, event)),
            iced::keyboard::listen().map(Message::Keyboard),
        ])
    }

    // run_single_instance never sets core.main_window in single-window mode,
    // so the framework's Action::Activate handler is a no-op; do it here.
    fn dbus_activation(&mut self, msg: cosmic::dbus_activation::Message) -> Task<Self::Message> {
        if matches!(msg.msg, cosmic::dbus_activation::Details::Activate) {
            let id = self.window_id.unwrap_or(iced::window::Id::RESERVED);
            return Task::batch([
                iced::runtime::window::minimize(id, false),
                iced::runtime::window::gain_focus(id),
            ]);
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Self::Message> {
        let content: Element<'_, Self::Message> = match self.mode {
            Mode::List => self.list_view(),
            Mode::Cleanup => self.cleanup_view(),
        };
        widget::container(content)
            .padding(16)
            .width(iced::Length::Fill)
            .height(iced::Length::Fill)
            .into()
    }
}

impl AppModel {
    fn filtered(&self) -> impl Iterator<Item = (usize, &Entry)> {
        let q = self.query.to_lowercase();
        self.entries
            .iter()
            .enumerate()
            .filter(move |(_, e)| q.is_empty() || e.preview.to_lowercase().contains(&q))
            .take(400)
    }

    fn entry_row<'a>(&'a self, pos: usize, entry: &'a Entry) -> Element<'a, Message> {
        let hovered = self.hovered == Some(pos);
        let row = widget::container(widget::text(&entry.preview))
            .padding([8, 12])
            .width(iced::Length::Fill)
            .style(move |theme: &cosmic::Theme| {
                let cosmic = theme.cosmic();
                iced::widget::container::Style {
                    background: hovered.then(|| {
                        iced::Background::Color(
                            cosmic.background(theme.transparent).component.hover.into(),
                        )
                    }),
                    border: iced::Border {
                        radius: cosmic.corner_radii.radius_s.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }
            });
        widget::mouse_area(row)
            .on_press(Message::Paste(entry.id))
            .on_enter(Message::Hover(Some(pos)))
            .on_exit(Message::Hover(None))
            .into()
    }

    fn list_view(&self) -> Element<'_, Message> {
        let input = widget::text_input("搜索剪切板历史…", &self.query)
            .on_input(Message::Query)
            .on_submit(|_| Message::Submit)
            .id(self.input_id.clone());

        let filtered: Vec<(usize, &Entry)> = self.filtered().collect();
        let mut list = widget::column::with_capacity(filtered.len() + 1).spacing(2);
        if filtered.is_empty() {
            let msg = if self.entries.is_empty() {
                "剪切板历史为空"
            } else {
                "没有匹配项"
            };
            list = list.push(widget::container(widget::text(msg)).padding(24));
        } else {
            for (pos, entry) in &filtered {
                list = list.push(self.entry_row(*pos, entry));
            }
        }

        let scroll = widget::scrollable(list)
            .height(iced::Length::Fill)
            .width(iced::Length::Fill);

        let footer = widget::row::with_children(vec![
            widget::text(format!("{} 条记录", filtered.len())).into(),
            widget::Space::new().width(iced::Length::Fill).into(),
            widget::button::standard("清理历史")
                .on_press(Message::OpenCleanup)
                .into(),
        ])
        .align_y(iced::Alignment::Center)
        .spacing(8);

        widget::column::with_children(vec![input.into(), scroll.into(), footer.into()])
            .spacing(12)
            .into()
    }

    fn cleanup_view(&self) -> Element<'_, Message> {
        let width = iced::Length::Fill;
        let column = widget::column::with_children(vec![
            widget::text::title3("清理剪切板历史").into(),
            widget::text("清理操作不可撤销").into(),
            widget::button::destructive("全清空（删除全部历史）")
                .width(width)
                .on_press(Message::WipeAll)
                .into(),
            widget::button::standard("保留最近 30 天")
                .width(width)
                .on_press(Message::Retain(30))
                .into(),
            widget::button::standard("保留最近 7 天")
                .width(width)
                .on_press(Message::Retain(7))
                .into(),
            widget::button::text("返回列表")
                .width(width)
                .on_press(Message::CancelCleanup)
                .into(),
        ])
        .spacing(12);

        widget::container(column)
            .width(iced::Length::Fill)
            .height(iced::Length::Fill)
            .into()
    }
}
