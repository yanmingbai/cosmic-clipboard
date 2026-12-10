use cosmic::app::{Core, Task};
use cosmic::iced::{self, Subscription};
use cosmic::iced::advanced::text::EllipsizeHeightLimit;
use cosmic::iced::widget::scrollable::{scroll_to, AbsoluteOffset, Direction, Scrollbar};
use cosmic::iced::widget::text::{Ellipsize, Wrapping};
use cosmic::prelude::*;
use cosmic::widget;
use cosmic::widget::segmented_button::{Entity, SingleSelectModel};
use cosmic::ApplicationExt;

use crate::i18n::{self, Lang};

const ROW_HEIGHT: f32 = 36.0;
const ROW_SPACING: f32 = 2.0;
const ACTION_ICON_SIZE: u16 = 20;
const ACTION_PANEL_HEIGHT: f32 = 64.0;
const TAB_HEIGHT: u16 = 30;
const CHROME_HEIGHT: f32 = 240.0;
const MAX_THUMBNAILS: usize = 40;
const MAX_THUMBNAIL_BYTES: usize = 1_500_000;
const THUMBNAIL_SIZE: f32 = 28.0;

pub struct Flags;

impl cosmic::app::CosmicFlags for Flags {
    type SubCommand = String;
    type Args = Vec<String>;
}

struct Entry {
    id: i64,
    preview: String,
    favorite: bool,
    pinned: bool,
    has_text: bool,
    has_image: bool,
    files: Vec<String>,
    thumbnail: Option<iced::widget::image::Handle>,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    List,
    Cleanup,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Filter {
    Text,
    Image,
    File,
    Favorites,
}

pub struct AppModel {
    core: Core,
    query: String,
    entries: Vec<Entry>,
    selected: Option<usize>,
    expanded: Option<i64>,
    filter: Filter,
    tabs: SingleSelectModel,
    mode: Mode,
    config: crate::config::Config,
    private: bool,
    input_id: widget::Id,
    scroll_id: widget::Id,
    scroll_top: f32,
    window_height: f32,
    window_id: Option<iced::window::Id>,
}

#[derive(Clone, Debug)]
pub enum Message {
    WindowEvent(iced::window::Id, iced::window::Event),
    WindowSize(iced::Size),
    Keyboard(iced::keyboard::Event),
    Query(String),
    Submit,
    Paste(i64),
    Hover(usize),
    ToggleExpand(i64),
    ToggleFavorite(i64),
    TogglePin(i64),
    DeleteEntry(i64),
    TabActivated(Entity),
    OpenCleanup,
    CancelCleanup,
    WipeAll,
    Retain(u32),
    OpenSettings,
    CloseSettings,
    SetPrivate(bool),
    SetMaxEntries(i64),
    SetRetainDays(u32),
    SetLang(Lang),
}

fn file_preview(lang: Lang, paths: &[String]) -> String {
    let Some(first) = paths.first() else {
        return String::new();
    };
    let name = std::path::Path::new(first)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| first.clone());
    if paths.len() == 1 {
        name
    } else {
        format!(
            "{name} {}",
            i18n::fill(i18n::text(lang).and_others, &paths.len().to_string())
        )
    }
}

fn load_entries(lang: Lang) -> Vec<Entry> {
    let Ok(db) = crate::db::Db::open_default() else {
        return Vec::new();
    };
    let mut thumbnails = 0usize;
    db.list_recent(500)
        .into_iter()
        .map(|e| {
            let thumbnail = if e.has_image && thumbnails < MAX_THUMBNAILS {
                db.content(e.id)
                    .filter(|(_, bytes)| bytes.len() <= MAX_THUMBNAIL_BYTES)
                    .map(|(_, bytes)| {
                        thumbnails += 1;
                        iced::widget::image::Handle::from_bytes(bytes)
                    })
            } else {
                None
            };
            let preview = if e.files.is_empty() {
                e.preview
            } else {
                file_preview(lang, &e.files)
            };
            Entry {
                id: e.id,
                preview,
                favorite: e.favorite,
                pinned: e.pinned,
                has_text: e.has_text,
                has_image: e.has_image,
                files: e.files,
                thumbnail,
            }
        })
        .collect()
}

fn build_tabs(lang: Lang) -> SingleSelectModel {
    let t = i18n::text(lang);
    let mut tabs = SingleSelectModel::default();
    tabs.text_ellipsize_end();
    tabs.insert().text(t.tab_text).data(Filter::Text).activate();
    tabs.insert().text(t.tab_image).data(Filter::Image);
    tabs.insert().text(t.tab_file).data(Filter::File);
    tabs.insert().text(t.tab_favorites).data(Filter::Favorites);
    tabs
}

fn state_icon<'a>(name: &'static str) -> Element<'a, Message> {
    let icon: widget::icon::Icon = widget::icon::from_name(name).into();
    icon.size(16).into()
}

fn action_style(theme: &cosmic::Theme, hover: bool, disabled: bool) -> cosmic::widget::button::Style {
    let cosmic = theme.cosmic();
    let container = cosmic.background(theme.transparent);
    let color = if disabled {
        container.component.on_disabled
    } else {
        container.component.on
    };
    cosmic::widget::button::Style {
        background: hover.then(|| iced::Background::Color(container.component.hover.into())),
        border_radius: cosmic.corner_radii.radius_s.into(),
        icon_color: Some(color.into()),
        text_color: Some(color.into()),
        ..cosmic::widget::button::Style::new()
    }
}

fn action_cell<'a>(
    icon: &'static str,
    label: &'static str,
    message: Option<Message>,
) -> Element<'a, Message> {
    let icon: widget::icon::Icon = widget::icon::from_name(icon).into();
    let content = widget::column::with_children(vec![
        icon.size(ACTION_ICON_SIZE).into(),
        widget::text(label).size(12).into(),
    ])
    // 内容必须占满按钮宽度再居中，否则图标和文字会贴在高亮框的左边。
    .width(iced::Length::Fill)
    .align_x(iced::Alignment::Center)
    .spacing(4);
    // 没有 on_press 的按钮会被主题按禁用态绘制，正好用作占位。
    widget::button::custom(content)
        .class(cosmic::theme::Button::Custom {
            active: Box::new(|_, theme| action_style(theme, false, false)),
            disabled: Box::new(|theme| action_style(theme, false, true)),
            hovered: Box::new(|_, theme| action_style(theme, true, false)),
            pressed: Box::new(|_, theme| action_style(theme, true, false)),
        })
        .width(iced::Length::Fill)
        .padding([6, 2, 6, 2])
        .on_press_maybe(message)
        .into()
}

fn paste_entry(id: i64) {
    let Ok(db) = crate::db::Db::open_default() else {
        return;
    };
    // Detached: our window dies first, focus returns, then Ctrl+V is injected.
    let script = if db
        .contents_all(id)
        .iter()
        .any(|(mime, _)| mime == "text/uri-list" || mime == "x-special/gnome-copied-files")
    {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        format!(
            "'{exe}' --serve {id} & sleep 0.8 && ydotool key -d 60 29:1 47:1 47:0 29:0",
            exe = exe.display()
        )
    } else {
        let Some((mime, bytes)) = db.content(id) else {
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
        format!(
            "wl-copy --type {mime} < {p} && rm -f {p} && sleep 0.5 && ydotool key -d 60 29:1 47:1 47:0 29:0",
            p = path.display()
        )
    };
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
        let config = crate::config::load();
        let mut app = AppModel {
            core,
            query: String::new(),
            entries: load_entries(config.lang),
            selected: None,
            expanded: None,
            filter: Filter::Text,
            tabs: build_tabs(config.lang),
            mode: Mode::List,
            config,
            private: crate::config::private_mode(),
            input_id: widget::Id::unique(),
            scroll_id: widget::Id::unique(),
            scroll_top: 0.0,
            window_height: 640.0,
            window_id: None,
        };
        app.set_header_title(i18n::text(config.lang).title.to_string());
        let focus = widget::text_input::focus(app.input_id.clone());
        (app, focus)
    }

    fn update(&mut self, message: Self::Message) -> Task<Self::Message> {
        match message {
            Message::WindowEvent(id, event) => {
                self.window_id = Some(id);
                if event == iced::window::Event::Focused {
                    self.entries = load_entries(self.config.lang);
                    self.selected = None;
                    self.scroll_top = 0.0;
                    return Task::batch([
                        widget::text_input::focus(self.input_id.clone()),
                        self.scroll_to_y(0.0),
                        iced::window::size(id)
                            .map(|size| cosmic::Action::App(Message::WindowSize(size))),
                    ]);
                }
                if event == iced::window::Event::Unfocused {
                    std::process::exit(0);
                }
                if event == iced::window::Event::Closed {
                    std::process::exit(0);
                }
                if let iced::window::Event::Resized(size) = event {
                    self.window_height = size.height;
                }
            }
            Message::WindowSize(size) => self.window_height = size.height,
            Message::Keyboard(iced::keyboard::Event::KeyPressed {
                key, modifiers, ..
            }) => {
                use iced::keyboard::key::Named;
                if modifiers.control() {
                    if let iced::keyboard::Key::Character(c) = &key {
                        let index = match c.as_str() {
                            "1" => Some(0),
                            "2" => Some(1),
                            "3" => Some(2),
                            "4" => Some(3),
                            _ => None,
                        };
                        if let Some(entity) = index.and_then(|i| self.tabs.iter().nth(i)) {
                            return self.activate_tab(entity);
                        }
                    }
                }
                match key {
                    iced::keyboard::Key::Named(Named::Escape) => {
                        if self.mode == Mode::List {
                            std::process::exit(0);
                        } else {
                            self.mode = Mode::List;
                            return widget::text_input::focus(self.input_id.clone());
                        }
                    }
                    iced::keyboard::Key::Named(Named::ArrowDown) if self.mode == Mode::List => {
                        return self.move_selection(true);
                    }
                    iced::keyboard::Key::Named(Named::ArrowUp) if self.mode == Mode::List => {
                        return self.move_selection(false);
                    }
                    _ => {}
                }
            }
            Message::Keyboard(_) => {}
            Message::Query(q) => {
                self.query = q;
                self.selected = None;
                self.scroll_top = 0.0;
                return self.scroll_to_y(0.0);
            }
            Message::Submit => {
                let target = self
                    .selected
                    .and_then(|pos| self.filtered().find(|(p, _)| *p == pos))
                    .or_else(|| self.filtered().next())
                    .map(|(_, entry)| entry.id);
                if let Some(id) = target {
                    paste_entry(id);
                    std::process::exit(0);
                }
            }
            Message::Paste(id) => {
                paste_entry(id);
                std::process::exit(0);
            }
            Message::Hover(pos) => self.selected = Some(pos),
            Message::ToggleExpand(id) => {
                self.expanded = if self.expanded == Some(id) {
                    None
                } else {
                    Some(id)
                };
            }
            Message::ToggleFavorite(id) => {
                if let Ok(db) = crate::db::Db::open_default() {
                    db.toggle_favorite(id);
                }
                self.expanded = None;
                self.entries = load_entries(self.config.lang);
            }
            Message::TogglePin(id) => {
                if let Ok(db) = crate::db::Db::open_default() {
                    db.toggle_pinned(id);
                }
                self.expanded = None;
                self.entries = load_entries(self.config.lang);
            }
            Message::DeleteEntry(id) => {
                if let Ok(db) = crate::db::Db::open_default() {
                    db.delete_entry(id);
                }
                self.expanded = None;
                self.selected = None;
                self.entries = load_entries(self.config.lang);
            }
            Message::TabActivated(entity) => return self.activate_tab(entity),
            Message::OpenCleanup => self.mode = Mode::Cleanup,
            Message::CancelCleanup => self.mode = Mode::List,
            Message::WipeAll => {
                if let Ok(mut db) = crate::db::Db::open_default() {
                    db.wipe();
                }
                self.entries = load_entries(self.config.lang);
                self.mode = Mode::List;
            }
            Message::Retain(days) => {
                if let Ok(mut db) = crate::db::Db::open_default() {
                    db.retain(days);
                }
                self.entries = load_entries(self.config.lang);
                self.mode = Mode::List;
            }
            Message::OpenSettings => self.mode = Mode::Settings,
            Message::CloseSettings => {
                self.mode = Mode::List;
                return widget::text_input::focus(self.input_id.clone());
            }
            Message::SetPrivate(on) => {
                if crate::config::set_private(on).is_ok() {
                    self.private = on;
                }
            }
            Message::SetMaxEntries(max) => {
                self.config.max_entries = max;
                if crate::config::save(&self.config).is_ok() {
                    if let Ok(mut db) = crate::db::Db::open_default() {
                        db.prune(max);
                    }
                    self.entries = load_entries(self.config.lang);
                }
            }
            Message::SetRetainDays(days) => {
                self.config.retain_days = days;
                if crate::config::save(&self.config).is_ok() {
                    if days > 0 {
                        if let Ok(mut db) = crate::db::Db::open_default() {
                            db.retain(days);
                        }
                        self.entries = load_entries(self.config.lang);
                    }
                }
            }
            Message::SetLang(lang) => {
                self.config.lang = lang;
                if crate::config::save(&self.config).is_ok() {
                    self.tabs = build_tabs(lang);
                    let index = match self.filter {
                        Filter::Text => 0,
                        Filter::Image => 1,
                        Filter::File => 2,
                        Filter::Favorites => 3,
                    };
                    let entity = self.tabs.iter().nth(index);
                    if let Some(entity) = entity {
                        self.tabs.activate(entity);
                    }
                    self.set_header_title(i18n::text(lang).title.to_string());
                    self.entries = load_entries(lang);
                }
            }
        }
        Task::none()
    }

    fn subscription(&self) -> Subscription<Self::Message> {
        Subscription::batch(vec![
            iced::window::events().map(|(id, event)| Message::WindowEvent(id, event)),
            // keyboard::listen() 只投递未被控件捕获的事件，搜索框聚焦时 Ctrl+数字会被输入框吃掉。
            iced::event::listen_with(|event, _status, _window| match event {
                iced::Event::Keyboard(event) => Some(Message::Keyboard(event)),
                _ => None,
            }),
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

    fn header_start(&self) -> Vec<Element<'_, Self::Message>> {
        vec![
            widget::button::icon(widget::icon::from_name("preferences-system-symbolic"))
                .on_press(Message::OpenSettings)
                .into(),
        ]
    }

    fn view(&self) -> Element<'_, Self::Message> {
        let content: Element<'_, Self::Message> = match self.mode {
            Mode::List => self.list_view(),
            Mode::Cleanup => self.cleanup_view(),
            Mode::Settings => self.settings_view(),
        };
        widget::container(content)
            .padding([16, 6, 16, 16])
            .width(iced::Length::Fill)
            .height(iced::Length::Fill)
            .into()
    }
}

impl AppModel {
    fn activate_tab(&mut self, entity: Entity) -> Task<Message> {
        self.tabs.activate(entity);
        if let Some(filter) = self.tabs.data::<Filter>(entity) {
            self.filter = *filter;
        }
        self.selected = None;
        self.scroll_top = 0.0;
        Task::batch([
            self.scroll_to_y(0.0),
            widget::text_input::focus(self.input_id.clone()),
        ])
    }

    fn filtered(&self) -> impl Iterator<Item = (usize, &Entry)> {
        let q = self.query.to_lowercase();
        let filter = self.filter;
        self.entries
            .iter()
            .enumerate()
            .filter(move |(_, e)| {
                let kind = match filter {
                    Filter::Text => e.has_text,
                    Filter::Image => e.has_image,
                    Filter::File => !e.files.is_empty(),
                    Filter::Favorites => e.favorite,
                };
                kind && (q.is_empty() || e.preview.to_lowercase().contains(&q))
            })
            .take(400)
    }

    fn scroll_to_y(&self, y: f32) -> Task<Message> {
        scroll_to(
            self.scroll_id.clone(),
            AbsoluteOffset {
                x: Some(0.0),
                y: Some(y),
            },
        )
    }

    fn row_height(&self, entry: &Entry) -> f32 {
        if self.expanded == Some(entry.id) {
            ROW_HEIGHT + ROW_SPACING + ACTION_PANEL_HEIGHT
        } else {
            ROW_HEIGHT
        }
    }

    fn ensure_visible(&mut self, index: usize) -> Task<Message> {
        let mut top = 0.0;
        let mut bottom = 0.0;
        for (i, (_, entry)) in self.filtered().enumerate() {
            let height = self.row_height(entry);
            if i == index {
                bottom = top + height;
                break;
            }
            top += height + ROW_SPACING;
        }
        let view = (self.window_height - CHROME_HEIGHT).max(ROW_HEIGHT);
        let target = if top < self.scroll_top {
            top
        } else if bottom > self.scroll_top + view {
            bottom - view
        } else {
            return Task::none();
        };
        self.scroll_top = target;
        self.scroll_to_y(target)
    }

    fn move_selection(&mut self, down: bool) -> Task<Message> {
        if self.mode != Mode::List {
            return Task::none();
        }
        let positions: Vec<usize> = self.filtered().map(|(pos, _)| pos).collect();
        if positions.is_empty() {
            return Task::none();
        }
        let current = self
            .selected
            .and_then(|sel| positions.iter().position(|&p| p == sel));
        let index = match (current, down) {
            (Some(i), true) => (i + 1).min(positions.len() - 1),
            (Some(i), false) => i.saturating_sub(1),
            (None, true) => 0,
            (None, false) => positions.len() - 1,
        };
        self.selected = Some(positions[index]);
        self.ensure_visible(index)
    }

    fn entry_row<'a>(&'a self, pos: usize, entry: &'a Entry) -> Element<'a, Message> {
        let t = i18n::text(self.config.lang);
        let selected = self.selected == Some(pos);
        let expanded = self.expanded == Some(entry.id);
        let missing = entry
            .files
            .iter()
            .any(|path| !std::path::Path::new(path).exists());
        let preview = if missing {
            format!("⚠ {}", entry.preview)
        } else {
            entry.preview.clone()
        };
        let mut label_items: Vec<Element<'a, Message>> = Vec::new();
        if entry.pinned {
            label_items.push(state_icon("pin-symbolic"));
        }
        if entry.favorite {
            label_items.push(state_icon("starred-symbolic"));
        }
        if let Some(handle) = &entry.thumbnail {
            label_items.push(
                widget::image(handle.clone())
                    .width(iced::Length::Fixed(THUMBNAIL_SIZE))
                    .height(iced::Length::Fixed(THUMBNAIL_SIZE))
                    .content_fit(iced::ContentFit::Contain)
                    .into(),
            );
        }
        label_items.push(
            widget::text(preview)
                .wrapping(Wrapping::None)
                .ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)))
                .width(iced::Length::Fill)
                .into(),
        );
        // 文本必须被限制在自己的盒子里，否则长文本会画到展开按钮和滚动条上面。
        let label = widget::container(
            widget::row::with_children(label_items)
                .align_y(iced::Alignment::Center)
                .spacing(8)
                .width(iced::Length::Fill),
        )
        .width(iced::Length::Fill)
        .clip(true);
        let label: Element<'a, Message> = if entry.files.is_empty() {
            label.into()
        } else {
            let hint = entry
                .files
                .iter()
                .map(|path| {
                    if std::path::Path::new(path).exists() {
                        path.clone()
                    } else {
                        format!("{path}{}", t.file_missing)
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            widget::tooltip(label, widget::text(hint), widget::tooltip::Position::Bottom).into()
        };
        let chevron = widget::button::icon(widget::icon::from_name(if expanded {
            "pan-up-symbolic"
        } else {
            "pan-down-symbolic"
        }))
        .on_press(Message::ToggleExpand(entry.id));
        let content = widget::row::with_children(vec![
            widget::mouse_area(label)
                .on_press(Message::Paste(entry.id))
                .on_enter(Message::Hover(pos))
                .into(),
            chevron.into(),
        ])
        .align_y(iced::Alignment::Center)
        .spacing(8);

        let row = widget::container(content)
            .padding([0, 4, 0, 8])
            .height(iced::Length::Fixed(ROW_HEIGHT))
            .align_y(iced::Alignment::Center)
            .clip(true)
            .width(iced::Length::Fill)
            .style(move |theme: &cosmic::Theme| {
                let cosmic = theme.cosmic();
                iced::widget::container::Style {
                    background: selected.then(|| {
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

        if !expanded {
            return row.into();
        }

        let panel = widget::container(
            widget::row::with_children(vec![
                action_cell("edit-find-symbolic", t.act_search, None),
                action_cell(
                    if entry.favorite {
                        "starred-symbolic"
                    } else {
                        "non-starred-symbolic"
                    },
                    t.act_favorite,
                    Some(Message::ToggleFavorite(entry.id)),
                ),
                action_cell("edit-symbolic", t.act_edit, None),
                action_cell("pin-symbolic", t.act_pin, Some(Message::TogglePin(entry.id))),
                action_cell(
                    "edit-delete-symbolic",
                    t.act_delete,
                    Some(Message::DeleteEntry(entry.id)),
                ),
                action_cell("object-select-symbolic", t.act_multi, None),
            ])
            .spacing(4),
        )
        .padding([4, 8, 8, 8])
        .width(iced::Length::Fill)
        .style(|theme: &cosmic::Theme| {
            let cosmic = theme.cosmic();
            let background = cosmic.background(theme.transparent);
            iced::widget::container::Style {
                background: Some(iced::Background::Color(background.component.base.into())),
                text_color: Some(background.component.on.into()),
                border: iced::Border {
                    radius: cosmic.corner_radii.radius_s.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        });

        widget::column::with_children(vec![row.into(), panel.into()])
            .spacing(ROW_SPACING)
            .into()
    }

    fn list_view(&self) -> Element<'_, Message> {
        let t = i18n::text(self.config.lang);
        let input = widget::text_input(t.search, &self.query)
            .on_input(Message::Query)
            .on_submit(|_| Message::Submit)
            .id(self.input_id.clone());

        let tabs = widget::segmented_button::horizontal(&self.tabs)
            .minimum_button_width(76)
            .maximum_button_width(250)
            .button_height(TAB_HEIGHT)
            .button_padding([8, 2, 8, 2])
            .button_alignment(iced::Alignment::Center)
            .style(cosmic::theme::SegmentedButton::TabBar)
            .on_activate(Message::TabActivated);

        let filtered: Vec<(usize, &Entry)> = self.filtered().collect();
        let mut list = widget::column::with_capacity(filtered.len() + 1).spacing(ROW_SPACING);
        if filtered.is_empty() {
            let msg = if self.entries.is_empty() {
                t.empty
            } else {
                t.no_match
            };
            list = list.push(widget::container(widget::text(msg)).padding(24));
        } else {
            for (pos, entry) in &filtered {
                list = list.push(self.entry_row(*pos, entry));
            }
        }

        let scroll = widget::scrollable(list)
            .id(self.scroll_id.clone())
            // 嵌入式滚动条始终占位，不会浮在收藏按钮和文本上面。
            .direction(Direction::Vertical(
                Scrollbar::new()
                    .width(8)
                    .scroller_width(8)
                    .padding(8)
                    .spacing(2),
            ))
            .height(iced::Length::Fill)
            .width(iced::Length::Fill);

        let footer = widget::row::with_children(vec![
            widget::text(i18n::fill(t.records, &filtered.len().to_string())).into(),
            widget::Space::new().width(iced::Length::Fill).into(),
            widget::button::standard(t.cleanup)
                .on_press(Message::OpenCleanup)
                .into(),
        ])
        .align_y(iced::Alignment::Center)
        .spacing(8);

        let header = widget::column::with_children(vec![input.into(), tabs.into()]).spacing(4);

        widget::column::with_children(vec![header.into(), scroll.into(), footer.into()])
            .spacing(12)
            .into()
    }

    fn cleanup_view(&self) -> Element<'_, Message> {
        let t = i18n::text(self.config.lang);
        let width = iced::Length::Fill;
        let column = widget::column::with_children(vec![
            widget::text::title3(t.cleanup_title).into(),
            widget::text(t.cleanup_note).into(),
            widget::button::destructive(t.wipe_all)
                .width(width)
                .on_press(Message::WipeAll)
                .into(),
            widget::button::standard(t.retain_30)
                .width(width)
                .on_press(Message::Retain(30))
                .into(),
            widget::button::standard(t.retain_7)
                .width(width)
                .on_press(Message::Retain(7))
                .into(),
            widget::button::text(t.back)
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

    fn settings_view(&self) -> Element<'_, Message> {
        let t = i18n::text(self.config.lang);
        let choice = |label: String, selected: bool, message: Message| -> Element<'_, Message> {
            let button = if selected {
                widget::button::suggested(label)
            } else {
                widget::button::standard(label)
            };
            button.on_press(message).into()
        };

        let private = widget::settings::item::builder(t.private)
            .description(t.private_desc)
            .control(
                widget::row::with_children(vec![
                    choice(t.on.to_string(), self.private, Message::SetPrivate(true)),
                    choice(t.off.to_string(), !self.private, Message::SetPrivate(false)),
                ])
                .spacing(4),
            );

        let max_entries = widget::settings::item::builder(t.max_entries)
            .description(t.max_entries_desc)
            .control(
                widget::row::with_children(crate::config::MAX_ENTRIES_OPTIONS.iter().map(|max| {
                    choice(
                        format!("{max}"),
                        self.config.max_entries == *max,
                        Message::SetMaxEntries(*max),
                    )
                }))
                .spacing(4),
            );

        let retain = widget::settings::item::builder(t.auto_clean)
            .description(t.auto_clean_desc)
            .control(
                widget::row::with_children(crate::config::RETAIN_DAYS_OPTIONS.iter().map(
                    |days| {
                        let label = if *days == 0 {
                            t.never.to_string()
                        } else {
                            i18n::fill(t.days, &days.to_string())
                        };
                        choice(
                            label,
                            self.config.retain_days == *days,
                            Message::SetRetainDays(*days),
                        )
                    },
                ))
                .spacing(4),
            );

        let record_section = widget::settings::section()
            .title(t.section_record)
            .add(private)
            .add(max_entries)
            .add(retain);

        let names: Vec<&'static str> = i18n::LANGS.iter().map(|lang| lang.native()).collect();
        let selected = i18n::LANGS
            .iter()
            .position(|lang| *lang == self.config.lang);
        let language = widget::settings::item::builder(t.language)
            .description(t.language_desc)
            .control(widget::dropdown(names, selected, |index| {
                Message::SetLang(i18n::LANGS.get(index).copied().unwrap_or(Lang::ZhCn))
            }));

        let interface_section = widget::settings::section()
            .title(t.section_interface)
            .add(language);

        widget::column::with_children(vec![
            widget::text::title3(t.settings).into(),
            widget::scrollable(widget::settings::view_column(vec![
                record_section.into(),
                interface_section.into(),
            ]))
            .height(iced::Length::Fill)
            .into(),
            widget::row::with_children(vec![
                widget::Space::new().width(iced::Length::Fill).into(),
                widget::button::standard(t.back)
                    .on_press(Message::CloseSettings)
                    .into(),
            ])
            .into(),
        ])
        .spacing(12)
        .into()
    }
}
