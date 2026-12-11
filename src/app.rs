use std::collections::BTreeSet;

use cosmic::ApplicationExt;
use cosmic::app::{Core, Task};
use cosmic::iced::advanced::text::EllipsizeHeightLimit;
use cosmic::iced::widget::scrollable::{AbsoluteOffset, Direction, Scrollbar, scroll_to};
use cosmic::iced::widget::text::{Ellipsize, Wrapping};
use cosmic::iced::{self, Subscription};
use cosmic::prelude::*;
use cosmic::widget;
use cosmic::widget::segmented_button::{Entity, SingleSelectModel};

use crate::i18n::{self, Lang};

const ROW_HEIGHT: f32 = 36.0;
const ROW_SPACING: f32 = 2.0;
const ACTION_ICON_SIZE: u16 = 20;
const ACTION_PANEL_HEIGHT: f32 = 64.0;
// 编辑框高度：约三个条目高。
const EDIT_HEIGHT: f32 = ROW_HEIGHT * 3.0;
// 编辑框下方按钮行的高度（按钮加内边距和间距的估算值）。
const EDIT_BUTTONS_HEIGHT: f32 = 48.0;
const PANEL_ACTIONS: usize = 6;
// 多选操作条：0=全选 1=合并 2=收藏 3=删除 4=取消。
const MULTI_ACTIONS: usize = 5;
const HEADER_BUTTONS: usize = 4;
const SEARCH_URL: &str = "https://www.bing.com/search?q=";
const SEARCH_QUERY_CHARS: usize = 200;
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
    Trash,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Filter {
    Text,
    Image,
    File,
    Favorites,
}

// 设置页里带弹出列表的控件。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DropdownField {
    MaxEntries,
    RetainDays,
    TrashDays,
    Lang,
}

// 同一水平高度的按钮算同一级：级内用左右键，级与级之间只用 Tab。
#[derive(Clone, Copy, Debug, PartialEq)]
enum FocusLevel {
    // 标题栏同一行的按钮，0=设置 1=最小化 2=最大化 3=关闭
    Header(usize),
    Search,
    // 分类页签层级，焦点落在条目上；条目之间只认上下键。
    Entry,
    Chevron,
    Panel(usize),
    Cleanup,
    // 列表为空：没有条目可聚焦，焦点清空；左右键仍按条目层级换页签。
    Empty,
    // 编辑框层级，0=编辑框 1=返回 2=保存。
    Editor(usize),
    // 多选操作条层级，0=全选 1=合并 2=收藏 3=删除 4=取消。
    MultiBar(usize),
}

pub struct AppModel {
    core: Core,
    query: String,
    entries: Vec<Entry>,
    selected: Option<usize>,
    hovered: Option<usize>,
    expanded: Option<i64>,
    editing: Option<i64>,
    edit_content: widget::text_editor::Content<cosmic::Renderer>,
    multi: bool,
    checked: BTreeSet<i64>,
    focus: FocusLevel,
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
    // 展开中的下拉框：控件和键盘高亮的选项。
    open_dropdown: Option<(DropdownField, usize)>,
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
    HoverEnd,
    ToggleExpand(i64),
    SearchEntry(i64),
    OpenEdit(i64),
    EditAction(widget::text_editor::Action),
    SaveEdit,
    CancelEdit,
    ToggleMulti,
    ToggleCheck(i64),
    MultiSelectAll,
    MultiMerge,
    MultiFavorite,
    MultiDelete,
    MultiCancel,
    ToggleFavorite(i64),
    TogglePin(i64),
    DeleteEntry(i64),
    TabActivated(Entity),
    OpenCleanup,
    CancelCleanup,
    WipeAll,
    Retain(u32),
    OpenTrash,
    RestoreEntry(i64),
    PurgeEntry(i64),
    EmptyTrash,
    OpenSettings,
    CloseSettings,
    SetPrivate(bool),
    SetMaxEntries(i64),
    SetRetainDays(u32),
    SetTrash(bool),
    SetTrashDays(u32),
    SetLang(Lang),
    OpenDropdown(DropdownField),
    CloseDropdown,
    DropdownPick(DropdownField, usize),
    Noop,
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

fn action_style(
    theme: &cosmic::Theme,
    focused: bool,
    hover: bool,
    placeholder: bool,
) -> cosmic::widget::button::Style {
    let cosmic = theme.cosmic();
    let container = cosmic.background(theme.transparent);
    let color = if placeholder {
        container.component.on_disabled
    } else {
        container.component.on
    };
    cosmic::widget::button::Style {
        background: hover.then(|| iced::Background::Color(container.component.hover.into())),
        border_radius: cosmic.corner_radii.radius_s.into(),
        outline_width: if focused { 1.0 } else { 0.0 },
        outline_color: cosmic.accent.base.into(),
        icon_color: Some(color.into()),
        text_color: Some(color.into()),
        ..cosmic::widget::button::Style::new()
    }
}

fn row_button_style(
    theme: &cosmic::Theme,
    focused: bool,
    hover: bool,
) -> cosmic::widget::button::Style {
    let cosmic = theme.cosmic();
    let container = cosmic.background(theme.transparent);
    cosmic::widget::button::Style {
        background: hover.then(|| iced::Background::Color(container.component.hover.into())),
        border_radius: cosmic.corner_radii.radius_s.into(),
        outline_width: if focused { 1.0 } else { 0.0 },
        outline_color: cosmic.accent.base.into(),
        icon_color: Some(container.component.on.into()),
        text_color: Some(container.component.on.into()),
        ..cosmic::widget::button::Style::new()
    }
}

fn action_cell<'a>(
    icon: &'static str,
    label: &'static str,
    id: widget::Id,
    message: Message,
    placeholder: bool,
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
    // 占位动作也要能聚焦：面板第一个按钮就是「搜索」，左右键要在六个按钮间移动。
    widget::button::custom(content)
        .id(id)
        .class(cosmic::theme::Button::Custom {
            active: Box::new(move |focused, theme| {
                action_style(theme, focused, false, placeholder)
            }),
            disabled: Box::new(move |theme| action_style(theme, false, false, placeholder)),
            hovered: Box::new(move |focused, theme| {
                action_style(theme, focused, true, placeholder)
            }),
            pressed: Box::new(move |focused, theme| {
                action_style(theme, focused, true, placeholder)
            }),
        })
        .width(iced::Length::Fill)
        .padding([6, 2, 6, 2])
        .on_press(message)
        .into()
}

fn chevron_id(entry_id: i64) -> widget::Id {
    widget::Id::from(format!("chevron-{entry_id}"))
}

fn entry_button_id(entry_id: i64) -> widget::Id {
    widget::Id::from(format!("entry-{entry_id}"))
}

fn panel_id(entry_id: i64, index: usize) -> widget::Id {
    widget::Id::from(format!("panel-{entry_id}-{index}"))
}

fn cleanup_id() -> widget::Id {
    widget::Id::new("cleanup")
}

fn editor_id() -> widget::Id {
    widget::Id::new("editor")
}

fn editor_back_id() -> widget::Id {
    widget::Id::new("editor-back")
}

fn editor_save_id() -> widget::Id {
    widget::Id::new("editor-save")
}

fn multi_id(index: usize) -> widget::Id {
    widget::Id::from(format!("multi-{index}"))
}

fn dropdown_id(field: DropdownField) -> widget::Id {
    widget::Id::from(format!("dropdown-{field:?}"))
}

// 清掉所有焦点：聚焦一个不存在的 id，会把其它可聚焦控件全部取消聚焦。
fn blur_all() -> Task<Message> {
    iced::widget::operation::focus(widget::Id::new("no-focus"))
}

// 连续走几步焦点链。原生导航每按一次 Tab 只走一步，跨级时用它补足剩下的步数。
fn next_steps(count: usize) -> Task<Message> {
    Task::batch(
        (0..count)
            .map(|_| iced::widget::operation::focus_next())
            .collect::<Vec<_>>(),
    )
}

fn prev_steps(count: usize) -> Task<Message> {
    Task::batch(
        (0..count)
            .map(|_| iced::widget::operation::focus_previous())
            .collect::<Vec<_>>(),
    )
}

// 整理搜索词：折叠空白并截断，避免超长 URL。
fn search_query(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(SEARCH_QUERY_CHARS)
        .collect()
}

// 百分号编码，避免查询内容破坏 URL 或带出额外参数。
fn encode_query(query: &str) -> String {
    let mut out = String::with_capacity(query.len());
    for byte in query.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

// 条目的文本内容：优先 text/plain，text/html 只取首个标签之前的文字。
fn entry_text(id: i64) -> Option<String> {
    let db = crate::db::Db::open_default().ok()?;
    db.contents_all(id)
        .into_iter()
        .filter(|(mime, _)| mime == "text/plain" || mime == "text/html")
        .min_by_key(|(mime, _)| if mime == "text/plain" { 0 } else { 1 })
        .map(|(mime, bytes)| {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            if mime == "text/html" {
                text.split('<').next().unwrap_or_default().to_string()
            } else {
                text
            }
        })
}

// 用默认浏览器搜索该条目的文本内容；没有文本内容时什么都不做。
fn search_entry(id: i64) -> bool {
    let Some(text) = entry_text(id) else {
        return false;
    };
    let query = search_query(&text);
    if query.is_empty() {
        return false;
    }
    std::process::Command::new("xdg-open")
        .arg(format!("{SEARCH_URL}{}", encode_query(&query)))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .is_ok()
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
            hovered: None,
            expanded: None,
            editing: None,
            edit_content: widget::text_editor::Content::new(),
            multi: false,
            checked: BTreeSet::new(),
            focus: FocusLevel::Search,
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
            open_dropdown: None,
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
                    self.purge_expired_trash();
                    self.entries = load_entries(self.config.lang);
                    self.selected = None;
                    self.expanded = None;
                    self.editing = None;
                    self.multi = false;
                    self.checked.clear();
                    self.open_dropdown = None;
                    self.focus = FocusLevel::Search;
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
            Message::Keyboard(iced::keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                use iced::keyboard::key::Named;
                if modifiers.control()
                    && let iced::keyboard::Key::Character(c) = &key
                {
                    let index = match c.as_str() {
                        "1" => Some(0),
                        "2" => Some(1),
                        "3" => Some(2),
                        "4" => Some(3),
                        _ => None,
                    };
                    // 编辑中不切页签，避免丢掉正在编辑的内容。
                    if let Some(entity) = index
                        .filter(|_| self.editing.is_none())
                        .and_then(|i| self.tabs.iter().nth(i))
                    {
                        self.focus = FocusLevel::Search;
                        return Task::batch([
                            self.activate_tab(entity),
                            widget::text_input::focus(self.input_id.clone()),
                        ]);
                    }
                }
                // 下拉框展开时键盘归它：上下键换高亮，Esc/Tab 只收起。
                // 回车交给触发按钮自己（它展开后发的就是选中消息），这里不拦，免得刚展开就被选掉。
                if let Some((field, highlight)) = self.open_dropdown {
                    let len = self.dropdown_options(field).0.len();
                    match &key {
                        iced::keyboard::Key::Named(Named::Escape)
                        | iced::keyboard::Key::Named(Named::Tab) => {
                            self.open_dropdown = None;
                            // 弹层里的按钮也在焦点链里，不把焦点拉回触发按钮，Tab 会跳到意外的位置。
                            return widget::button::focus(dropdown_id(field));
                        }
                        iced::keyboard::Key::Named(Named::ArrowDown) => {
                            self.open_dropdown = Some((field, (highlight + 1) % len));
                            return Task::none();
                        }
                        iced::keyboard::Key::Named(Named::ArrowUp) => {
                            self.open_dropdown = Some((field, (highlight + len - 1) % len));
                            return Task::none();
                        }
                        _ => {}
                    }
                }
                match key {
                    iced::keyboard::Key::Named(Named::Escape) => {
                        if self.editing.is_some() {
                            // 编辑中按 Esc 等同点「返回」，否则会直接退出丢掉编辑内容。
                            return self.close_edit();
                        }
                        if self.multi {
                            // 多选中按 Esc 只退出多选，不退出应用。
                            return self.exit_multi();
                        }
                        if self.mode == Mode::List {
                            std::process::exit(0);
                        } else {
                            self.mode = Mode::List;
                            self.focus = FocusLevel::Search;
                            return widget::text_input::focus(self.input_id.clone());
                        }
                    }
                    iced::keyboard::Key::Named(Named::Tab) => {
                        return self.tab_pressed(modifiers.shift());
                    }
                    iced::keyboard::Key::Named(Named::ArrowDown) => {
                        return self.vertical(true);
                    }
                    iced::keyboard::Key::Named(Named::ArrowUp) => {
                        return self.vertical(false);
                    }
                    iced::keyboard::Key::Named(Named::ArrowLeft) => {
                        return self.horizontal(false);
                    }
                    iced::keyboard::Key::Named(Named::ArrowRight) => {
                        return self.horizontal(true);
                    }
                    // 按钮只认回车，空格留给多选切换勾选；搜索框里不抢空格。
                    iced::keyboard::Key::Character(c)
                        if c.as_str() == " " && self.multi && self.focus == FocusLevel::Entry =>
                    {
                        let target = self.selected_entry().map(|(_, entry)| entry.id);
                        if let Some(id) = target {
                            return self.toggle_check(id);
                        }
                    }
                    _ => {}
                }
            }
            Message::Keyboard(_) => {}
            Message::Query(q) => {
                self.query = q;
                self.selected = None;
                self.expanded = None;
                self.checked.clear();
                self.focus = FocusLevel::Search;
                self.scroll_top = 0.0;
                return self.scroll_to_y(0.0);
            }
            Message::Submit => {
                if self.multi {
                    // 多选模式下回车只切换勾选，不粘贴。
                    return Task::none();
                }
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
            Message::Hover(pos) => self.hovered = Some(pos),
            Message::HoverEnd => self.hovered = None,
            Message::ToggleExpand(id) => {
                let pos = self.filtered().find(|(_, e)| e.id == id).map(|(p, _)| p);
                if let Some(pos) = pos {
                    self.selected = Some(pos);
                }
                self.editing = None;
                self.expanded = if self.expanded == Some(id) {
                    None
                } else {
                    Some(id)
                };
                // 打开下拉后自动聚焦面板第一个按钮「搜索」。
                return if self.expanded.is_some() {
                    self.focus = FocusLevel::Panel(0);
                    widget::button::focus(panel_id(id, 0))
                } else {
                    self.focus = FocusLevel::Chevron;
                    widget::button::focus(chevron_id(id))
                };
            }
            Message::SearchEntry(id) => {
                // 只搜索带文本内容的条目；纯图片、纯文件条目点了没反应，面板也不收起。
                let has_text = self.entries.iter().any(|e| e.id == id && e.has_text);
                if has_text && search_entry(id) {
                    self.expanded = None;
                    self.focus = FocusLevel::Chevron;
                    return widget::button::focus(chevron_id(id));
                }
            }
            Message::OpenEdit(id) => {
                // 只编辑带文本内容的条目；纯图片、纯文件条目点了没反应。
                let has_text = self.entries.iter().any(|e| e.id == id && e.has_text);
                let Some(text) = has_text.then(|| entry_text(id)).flatten() else {
                    return Task::none();
                };
                self.edit_content = widget::text_editor::Content::with_text(&text);
                self.editing = Some(id);
                self.expanded = None;
                let pos = self.filtered().find(|(_, e)| e.id == id).map(|(p, _)| p);
                if let Some(pos) = pos {
                    self.selected = Some(pos);
                }
                self.focus = FocusLevel::Editor(0);
                return iced::widget::operation::focus(editor_id());
            }
            Message::EditAction(action) => self.edit_content.perform(action),
            Message::SaveEdit => {
                if let Some(id) = self.editing {
                    let text = self.edit_content.text();
                    if let Ok(mut db) = crate::db::Db::open_default() {
                        db.update_text(id, &text);
                    }
                    self.entries = load_entries(self.config.lang);
                }
                return self.close_edit();
            }
            Message::CancelEdit => return self.close_edit(),
            Message::ToggleMulti => {
                if self.multi {
                    return self.exit_multi();
                }
                self.multi = true;
                self.checked.clear();
                self.expanded = None;
                self.editing = None;
                return self.focus_entry();
            }
            Message::ToggleCheck(id) => return self.toggle_check(id),
            Message::MultiSelectAll => {
                let ids: Vec<i64> = self.filtered().map(|(_, entry)| entry.id).collect();
                if ids.iter().all(|id| self.checked.contains(id)) {
                    self.checked.clear();
                } else {
                    self.checked.extend(ids);
                }
            }
            Message::MultiMerge => {
                // 按列表顺序把选中的文本拼成一条新条目；没有文本的条目跳过。
                let texts: Vec<String> = self
                    .filtered()
                    .map(|(_, entry)| entry.id)
                    .filter(|id| self.checked.contains(id))
                    .filter_map(entry_text)
                    .filter(|text| !text.is_empty())
                    .collect();
                if texts.is_empty() {
                    return Task::none();
                }
                let merged = texts.join("\n");
                if let Ok(mut db) = crate::db::Db::open_default() {
                    db.insert_entry(vec![("text/plain".to_string(), merged.into_bytes())]);
                }
                self.entries = load_entries(self.config.lang);
                // 列表重排后旧位置已经对不上，焦点回落到第一行。
                self.selected = None;
                return self.exit_multi();
            }
            Message::MultiFavorite => {
                // 已经是收藏的条目保持不变，只把没收藏的加进去。
                let targets: Vec<i64> = self
                    .entries
                    .iter()
                    .filter(|entry| self.checked.contains(&entry.id) && !entry.favorite)
                    .map(|entry| entry.id)
                    .collect();
                if targets.is_empty() {
                    return Task::none();
                }
                if let Ok(db) = crate::db::Db::open_default() {
                    for id in targets {
                        db.toggle_favorite(id);
                    }
                }
                self.entries = load_entries(self.config.lang);
                // 列表重排后旧位置已经对不上，焦点回落到第一行。
                self.selected = None;
                return self.exit_multi();
            }
            Message::MultiDelete => {
                if self.checked.is_empty() {
                    return Task::none();
                }
                if let Ok(db) = crate::db::Db::open_default() {
                    for id in &self.checked {
                        self.remove_entry(&db, *id);
                    }
                }
                self.entries = load_entries(self.config.lang);
                // 列表重排后旧位置已经对不上，焦点回落到第一行。
                self.selected = None;
                return self.exit_multi();
            }
            Message::MultiCancel => return self.exit_multi(),
            Message::ToggleFavorite(id) => {
                if let Ok(db) = crate::db::Db::open_default() {
                    db.toggle_favorite(id);
                }
                self.expanded = None;
                self.entries = load_entries(self.config.lang);
                self.focus = FocusLevel::Chevron;
                return widget::button::focus(chevron_id(id));
            }
            Message::TogglePin(id) => {
                if let Ok(db) = crate::db::Db::open_default() {
                    db.toggle_pinned(id);
                }
                self.expanded = None;
                self.entries = load_entries(self.config.lang);
                self.focus = FocusLevel::Chevron;
                return widget::button::focus(chevron_id(id));
            }
            Message::DeleteEntry(id) => {
                if let Ok(db) = crate::db::Db::open_default() {
                    self.remove_entry(&db, id);
                }
                let index = self
                    .filtered()
                    .position(|(_, entry)| entry.id == id)
                    .unwrap_or(0);
                self.expanded = None;
                self.entries = load_entries(self.config.lang);
                // 删除后焦点落到顶上来的那一行；列表空了才回搜索框。
                let next = self
                    .filtered()
                    .nth(index)
                    .map(|(pos, entry)| (pos, entry.id));
                self.selected = next.map(|(pos, _)| pos);
                return match next {
                    Some((_, entry_id)) => {
                        self.focus = FocusLevel::Entry;
                        widget::button::focus(entry_button_id(entry_id))
                    }
                    None => {
                        self.focus = FocusLevel::Search;
                        widget::text_input::focus(self.input_id.clone())
                    }
                };
            }
            Message::TabActivated(entity) => {
                // 鼠标点页签等同切换到条目层级，焦点落在该页签第一个条目。
                self.editing = None;
                self.focus = FocusLevel::Entry;
                return Task::batch([self.activate_tab(entity), self.focus_entry()]);
            }
            Message::OpenCleanup => {
                self.mode = Mode::Cleanup;
                self.focus = FocusLevel::Cleanup;
            }
            Message::CancelCleanup => {
                self.mode = Mode::List;
                self.focus = FocusLevel::Search;
                return widget::text_input::focus(self.input_id.clone());
            }
            Message::WipeAll => {
                if let Ok(mut db) = crate::db::Db::open_default() {
                    db.wipe();
                }
                self.entries = load_entries(self.config.lang);
                self.mode = Mode::List;
                self.selected = None;
                self.expanded = None;
                self.focus = FocusLevel::Search;
                return widget::text_input::focus(self.input_id.clone());
            }
            Message::Retain(days) => {
                if let Ok(mut db) = crate::db::Db::open_default() {
                    db.retain(days);
                }
                self.entries = load_entries(self.config.lang);
                self.mode = Mode::List;
                self.selected = None;
                self.expanded = None;
                self.focus = FocusLevel::Search;
                return widget::text_input::focus(self.input_id.clone());
            }
            Message::OpenTrash => {
                self.purge_expired_trash();
                self.mode = Mode::Trash;
            }
            Message::RestoreEntry(id) => {
                if let Ok(db) = crate::db::Db::open_default() {
                    db.restore_entry(id);
                }
                self.entries = load_entries(self.config.lang);
            }
            Message::PurgeEntry(id) => {
                if let Ok(db) = crate::db::Db::open_default() {
                    db.purge_entry(id);
                }
            }
            Message::EmptyTrash => {
                if let Ok(db) = crate::db::Db::open_default() {
                    db.empty_trash();
                }
            }
            Message::OpenSettings => {
                self.mode = Mode::Settings;
                self.open_dropdown = None;
                self.focus = FocusLevel::Header(0);
            }
            Message::CloseSettings => {
                self.mode = Mode::List;
                self.open_dropdown = None;
                self.focus = FocusLevel::Search;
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
                if crate::config::save(&self.config).is_ok() && days > 0 {
                    if let Ok(mut db) = crate::db::Db::open_default() {
                        db.retain(days);
                    }
                    self.entries = load_entries(self.config.lang);
                }
            }
            Message::SetTrash(on) => {
                self.config.trash = on;
                let _ = crate::config::save(&self.config);
            }
            Message::SetTrashDays(days) => {
                self.config.trash_days = days;
                if crate::config::save(&self.config).is_ok() {
                    self.purge_expired_trash();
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
            Message::OpenDropdown(field) => {
                let highlight = self.dropdown_options(field).1.unwrap_or(0);
                self.open_dropdown = Some((field, highlight));
                // 焦点留在触发按钮上，展开后回车才会走按钮的选中消息。
                return widget::button::focus(dropdown_id(field));
            }
            Message::CloseDropdown => {
                self.open_dropdown = None;
            }
            Message::DropdownPick(field, index) => {
                self.open_dropdown = None;
                let defaults = crate::config::Config::default();
                let message = match field {
                    DropdownField::MaxEntries => Message::SetMaxEntries(
                        crate::config::MAX_ENTRIES_OPTIONS
                            .get(index)
                            .copied()
                            .unwrap_or(defaults.max_entries),
                    ),
                    DropdownField::RetainDays => Message::SetRetainDays(
                        crate::config::RETAIN_DAYS_OPTIONS
                            .get(index)
                            .copied()
                            .unwrap_or(defaults.retain_days),
                    ),
                    DropdownField::TrashDays => Message::SetTrashDays(
                        crate::config::TRASH_DAYS_OPTIONS
                            .get(index)
                            .copied()
                            .unwrap_or(defaults.trash_days),
                    ),
                    DropdownField::Lang => {
                        Message::SetLang(i18n::LANGS.get(index).copied().unwrap_or(defaults.lang))
                    }
                };
                return Task::batch([
                    self.update(message),
                    // 收起弹层后焦点会丢，重新落回触发按钮才能接着用键盘。
                    widget::button::focus(dropdown_id(field)),
                ]);
            }
            Message::Noop => {}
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
            Mode::Trash => self.trash_view(),
        };
        widget::container(content)
            .padding([16, 6, 16, 16])
            .width(iced::Length::Fill)
            .height(iced::Length::Fill)
            .into()
    }
}

impl AppModel {
    // 下拉框的选项文案和当前值所在的序号。
    fn dropdown_options(&self, field: DropdownField) -> (Vec<String>, Option<usize>) {
        let t = i18n::text(self.config.lang);
        match field {
            DropdownField::MaxEntries => (
                crate::config::MAX_ENTRIES_OPTIONS
                    .iter()
                    .map(|max| {
                        if *max == 0 {
                            t.forever.to_string()
                        } else {
                            max.to_string()
                        }
                    })
                    .collect(),
                crate::config::MAX_ENTRIES_OPTIONS
                    .iter()
                    .position(|max| *max == self.config.max_entries),
            ),
            DropdownField::RetainDays => (
                crate::config::RETAIN_DAYS_OPTIONS
                    .iter()
                    .map(|days| {
                        if *days == 0 {
                            t.never.to_string()
                        } else {
                            i18n::fill(t.days, &days.to_string())
                        }
                    })
                    .collect(),
                crate::config::RETAIN_DAYS_OPTIONS
                    .iter()
                    .position(|days| *days == self.config.retain_days),
            ),
            DropdownField::TrashDays => (
                crate::config::TRASH_DAYS_OPTIONS
                    .iter()
                    .map(|days| i18n::fill(t.days, &days.to_string()))
                    .collect(),
                crate::config::TRASH_DAYS_OPTIONS
                    .iter()
                    .position(|days| *days == self.config.trash_days),
            ),
            DropdownField::Lang => (
                i18n::LANGS
                    .iter()
                    .map(|lang| lang.native().to_string())
                    .collect(),
                i18n::LANGS
                    .iter()
                    .position(|lang| *lang == self.config.lang),
            ),
        }
    }

    // 自绘下拉框：触发按钮可聚焦，展开后由键盘和鼠标共用同一个选中动作。
    fn dropdown_control(&self, field: DropdownField) -> Element<'_, Message> {
        let (labels, selected) = self.dropdown_options(field);
        let highlight = self
            .open_dropdown
            .filter(|(open, _)| *open == field)
            .map(|(_, index)| index);
        let label = selected
            .and_then(|index| labels.get(index))
            .cloned()
            .unwrap_or_default();
        let trigger = widget::button::standard(label)
            .id(dropdown_id(field))
            .trailing_icon(
                widget::icon::from_name("pan-down-symbolic")
                    .size(16)
                    .handle(),
            )
            .on_press(match highlight {
                Some(index) => Message::DropdownPick(field, index),
                None => Message::OpenDropdown(field),
            });
        let Some(highlight) = highlight else {
            return trigger.into();
        };
        let items: Vec<Element<'_, Message>> = labels
            .iter()
            .enumerate()
            .map(|(index, text)| {
                let button = if index == highlight {
                    widget::button::standard(text.clone())
                } else {
                    widget::button::text(text.clone())
                };
                button
                    .width(iced::Length::Fill)
                    .on_press(Message::DropdownPick(field, index))
                    .into()
            })
            .collect();
        let menu = widget::container(widget::column::with_children(items).spacing(2))
            .padding(4)
            .class(cosmic::theme::Container::Dropdown);
        widget::popover(trigger)
            .popup(menu)
            .position(cosmic::widget::popover::Position::Bottom)
            .on_close(Message::CloseDropdown)
            .into()
    }

    // 手动删除：开着回收站就软删除，关掉才直接物理删除。
    fn remove_entry(&self, db: &crate::db::Db, id: i64) {
        if self.config.trash {
            db.trash_entry(id);
        } else {
            db.delete_entry(id);
        }
    }

    // 回收站里超过保留天数的条目顺手清掉；开关关着也照清。
    fn purge_expired_trash(&self) {
        if let Ok(db) = crate::db::Db::open_default() {
            db.purge_trash(self.config.trash_days);
        }
    }

    fn activate_tab(&mut self, entity: Entity) -> Task<Message> {
        self.tabs.activate(entity);
        if let Some(filter) = self.tabs.data::<Filter>(entity) {
            self.filter = *filter;
        }
        self.selected = None;
        self.expanded = None;
        self.checked.clear();
        self.scroll_top = 0.0;
        self.scroll_to_y(0.0)
    }

    // 当前选中行；选中行为空或已被过滤掉时回落到第一行。
    fn selected_entry(&self) -> Option<(usize, &Entry)> {
        let filtered: Vec<(usize, &Entry)> = self.filtered().collect();
        self.selected
            .and_then(|sel| filtered.iter().find(|(pos, _)| *pos == sel).copied())
            .or_else(|| filtered.first().copied())
    }

    // 选中行是否真的渲染成了可聚焦按钮（只有选中行才进焦点链）。
    fn row_selected(&self) -> bool {
        self.selected
            .is_some_and(|sel| self.filtered().any(|(pos, _)| pos == sel))
    }

    // 收起编辑框回到列表主页面，焦点落回刚编辑的那一行。
    fn close_edit(&mut self) -> Task<Message> {
        let Some(id) = self.editing.take() else {
            return Task::none();
        };
        self.edit_content = widget::text_editor::Content::new();
        let pos = self
            .filtered()
            .find(|(_, entry)| entry.id == id)
            .map(|(p, _)| p);
        match pos {
            Some(pos) => {
                self.selected = Some(pos);
                self.focus = FocusLevel::Entry;
                widget::button::focus(entry_button_id(id))
            }
            None => self.focus_entry(),
        }
    }

    // 编辑框层级内的 Tab：编辑框 → 返回 → 保存 → 回到编辑框，首尾循环。
    // 原生导航每按一次只走一步，跨回绕时用相对步数补足。
    fn edit_tab(&mut self, shift: bool) -> Task<Message> {
        let current = match self.focus {
            FocusLevel::Editor(index) => index,
            _ => 0,
        };
        if shift {
            self.focus = FocusLevel::Editor((current + 2) % 3);
            // 编辑框后退一步落到下拉按钮，再往前走三步才回到「保存」。
            return if current == 0 {
                next_steps(3)
            } else {
                Task::none()
            };
        }
        self.focus = FocusLevel::Editor((current + 1) % 3);
        // 「保存」前进一步落到「清理历史」，再往后退三步才回到编辑框。
        if current == 2 {
            prev_steps(3)
        } else {
            Task::none()
        }
    }

    // 勾选或取消勾选一条，并把选中行跟过去，之后键盘从这一行继续。
    fn toggle_check(&mut self, id: i64) -> Task<Message> {
        if !self.checked.remove(&id) {
            self.checked.insert(id);
        }
        let pos = self
            .filtered()
            .find(|(_, entry)| entry.id == id)
            .map(|(p, _)| p);
        if let Some(pos) = pos {
            self.selected = Some(pos);
        }
        self.focus_entry()
    }

    // 退出多选模式：清空勾选，焦点回到当前行。
    fn exit_multi(&mut self) -> Task<Message> {
        self.multi = false;
        self.checked.clear();
        self.focus_entry()
    }

    // 多选模式的 Tab：条目 → 操作条 → 标题栏，操作条内部用左右键。
    // 多选时没有下拉按钮和「清理历史」，焦点链比普通模式短。
    fn multi_tab(&mut self, shift: bool) -> Task<Message> {
        if shift {
            return match self.focus {
                FocusLevel::Search => {
                    self.focus = FocusLevel::Header(HEADER_BUTTONS - 1);
                    prev_steps(1)
                }
                // 条目上面还夹着页签栏，多退一步才回到搜索框。
                FocusLevel::Entry => {
                    self.focus = FocusLevel::Search;
                    prev_steps(1)
                }
                // 操作条前面就是条目按钮，多退一步。
                FocusLevel::MultiBar(index) => {
                    self.focus = FocusLevel::Entry;
                    prev_steps(index)
                }
                FocusLevel::Header(index) => {
                    self.focus = FocusLevel::MultiBar(MULTI_ACTIONS - 1);
                    prev_steps(index)
                }
                _ => Task::none(),
            };
        }
        match self.focus {
            FocusLevel::Header(index) => {
                self.focus = FocusLevel::Search;
                next_steps(HEADER_BUTTONS - 1 - index)
            }
            FocusLevel::Search => self.focus_entry(),
            FocusLevel::Entry => {
                self.focus = FocusLevel::MultiBar(0);
                Task::none()
            }
            // 操作条是控件树里最后一级，再往前就回绕到标题栏。
            FocusLevel::MultiBar(index) => {
                self.focus = FocusLevel::Header(0);
                next_steps(MULTI_ACTIONS - 1 - index)
            }
            _ => Task::none(),
        }
    }

    fn focus_entry(&mut self) -> Task<Message> {
        let target = self.selected_entry().map(|(pos, entry)| (pos, entry.id));
        match target {
            Some((pos, entry_id)) => {
                self.selected = Some(pos);
                self.focus = FocusLevel::Entry;
                widget::button::focus(entry_button_id(entry_id))
            }
            None => {
                // 列表为空时没有条目可聚焦，清掉焦点，避免误点亮「清理历史」。
                self.focus = FocusLevel::Empty;
                blur_all()
            }
        }
    }

    // Tab 只负责跨级：标题栏 → 搜索框 → 条目（落在该页签第一个条目）→ 该条目的下拉按钮
    // →（展开时）面板第一个按钮 → 清理历史 → 标题栏。同级之间只用左右键。
    //
    // 控件树里同级按钮紧挨着，而 libcosmic 的原生导航每按一次只走一个焦点控件，
    // 所以跨级时要补足步数（原生那一步也算在内）。
    fn tab_pressed(&mut self, shift: bool) -> Task<Message> {
        if self.mode != Mode::List {
            return Task::none();
        }
        if self.editing.is_some() {
            return self.edit_tab(shift);
        }
        if self.multi {
            return self.multi_tab(shift);
        }
        if shift {
            let has_row = self.row_selected();
            return match self.focus {
                // 搜索框自己捕获了 Tab，原生导航不会触发。
                FocusLevel::Search => {
                    self.focus = FocusLevel::Header(HEADER_BUTTONS - 1);
                    prev_steps(1)
                }
                // 条目上面还夹着页签栏，多退一步才回到搜索框。
                FocusLevel::Entry => {
                    self.focus = FocusLevel::Search;
                    prev_steps(1)
                }
                FocusLevel::Chevron => {
                    self.focus = FocusLevel::Entry;
                    Task::none()
                }
                // 面板六个按钮同级，Tab 直接退回下拉按钮。
                FocusLevel::Panel(index) => {
                    self.focus = FocusLevel::Chevron;
                    prev_steps(index)
                }
                FocusLevel::Cleanup => {
                    if self.expanded.is_some() {
                        self.focus = FocusLevel::Panel(PANEL_ACTIONS - 1);
                        Task::none()
                    } else if has_row {
                        self.focus = FocusLevel::Chevron;
                        Task::none()
                    } else {
                        // 没有选中行时条目和下拉按钮都不在焦点链里，退两级回到搜索框。
                        self.focus = FocusLevel::Search;
                        prev_steps(1)
                    }
                }
                // 标题栏四个按钮同级，Tab 一次退到清理历史（回绕）。
                FocusLevel::Header(index) => {
                    self.focus = FocusLevel::Cleanup;
                    prev_steps(index)
                }
                // 焦点为空时原生导航会落到焦点链的最后一个控件。
                FocusLevel::Empty => {
                    self.focus = FocusLevel::Cleanup;
                    Task::none()
                }
                FocusLevel::Editor(_) | FocusLevel::MultiBar(_) => Task::none(),
            };
        }
        match self.focus {
            FocusLevel::Header(index) => {
                self.focus = FocusLevel::Search;
                next_steps(HEADER_BUTTONS - 1 - index)
            }
            // 搜索框捕获了 Tab：直接落到该页签第一个条目；列表为空时落到下一级「清理历史」。
            FocusLevel::Search => {
                if self.selected_entry().is_some() {
                    self.focus_entry()
                } else {
                    self.focus = FocusLevel::Cleanup;
                    widget::button::focus(cleanup_id())
                }
            }
            FocusLevel::Entry => {
                self.focus = FocusLevel::Chevron;
                Task::none()
            }
            FocusLevel::Chevron => {
                self.focus = if self.expanded.is_some() {
                    FocusLevel::Panel(0)
                } else {
                    FocusLevel::Cleanup
                };
                Task::none()
            }
            // 面板六个按钮同级，Tab 直接跨到清理历史。
            FocusLevel::Panel(index) => {
                self.focus = FocusLevel::Cleanup;
                next_steps(PANEL_ACTIONS - 1 - index)
            }
            FocusLevel::Cleanup => {
                self.focus = FocusLevel::Header(0);
                Task::none()
            }
            // 焦点为空时原生导航会落到焦点链的第一个控件（标题栏「设置」）。
            FocusLevel::Empty => {
                self.focus = FocusLevel::Header(0);
                Task::none()
            }
            FocusLevel::Editor(_) | FocusLevel::MultiBar(_) => Task::none(),
        }
    }

    // 左右键只在同一级内移动，不跨级，级内首尾循环；条目层级用左右键换分类页签。
    fn horizontal(&mut self, right: bool) -> Task<Message> {
        if self.mode != Mode::List || self.editing.is_some() {
            // 编辑中方向键归编辑框用。
            return Task::none();
        }
        if self.multi {
            // 多选时左右键只在操作条内移动，条目层级不换页签，免得丢掉勾选。
            return match self.focus {
                FocusLevel::MultiBar(index) => {
                    let next = if right {
                        (index + 1) % MULTI_ACTIONS
                    } else {
                        (index + MULTI_ACTIONS - 1) % MULTI_ACTIONS
                    };
                    self.focus = FocusLevel::MultiBar(next);
                    widget::button::focus(multi_id(next))
                }
                _ => Task::none(),
            };
        }
        // 条目层级（含列表为空、焦点落在清理历史或被清空时）用左右键换页签，否则空的页签会卡死。
        let tab_level = match self.focus {
            FocusLevel::Entry | FocusLevel::Empty => true,
            FocusLevel::Cleanup => self.selected_entry().is_none(),
            _ => false,
        };
        if tab_level {
            let current: usize = match self.filter {
                Filter::Text => 0,
                Filter::Image => 1,
                Filter::File => 2,
                Filter::Favorites => 3,
            };
            let count = self.tabs.iter().count();
            let next = if right {
                (current + 1) % count
            } else {
                (current + count - 1) % count
            };
            if next == current {
                return Task::none();
            }
            let entity = self.tabs.iter().nth(next);
            return match entity {
                // 换页签后焦点落在新页签的第一个条目。
                Some(entity) => Task::batch([self.activate_tab(entity), self.focus_entry()]),
                None => Task::none(),
            };
        }
        match self.focus {
            FocusLevel::Header(index) => {
                let next = if right {
                    (index + 1) % HEADER_BUTTONS
                } else {
                    (index + HEADER_BUTTONS - 1) % HEADER_BUTTONS
                };
                self.focus = FocusLevel::Header(next);
                // 标题栏按钮没有 id，只能靠相对步数在焦点链里移动；回绕时反向走。
                if next > index {
                    next_steps(next - index)
                } else {
                    prev_steps(index - next)
                }
            }
            FocusLevel::Panel(index) => {
                let Some(entry_id) = self.expanded else {
                    return Task::none();
                };
                let next = if right {
                    (index + 1) % PANEL_ACTIONS
                } else {
                    (index + PANEL_ACTIONS - 1) % PANEL_ACTIONS
                };
                self.focus = FocusLevel::Panel(next);
                widget::button::focus(panel_id(entry_id, next))
            }
            // 搜索框的左右键要留给光标。
            _ => Task::none(),
        }
    }

    // 上下键只负责浏览条目。
    fn vertical(&mut self, down: bool) -> Task<Message> {
        if self.mode != Mode::List || self.editing.is_some() {
            // 编辑中方向键归编辑框用。
            return Task::none();
        }
        match self.focus {
            FocusLevel::Entry | FocusLevel::Chevron => {
                self.expanded = None;
                let task = self.move_selection(down);
                Task::batch([task, self.focus_entry()])
            }
            // 搜索框里保持原有行为：只移动高亮，焦点留在输入框。
            FocusLevel::Search => self.move_selection(down),
            _ => Task::none(),
        }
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
        if self.editing == Some(entry.id) {
            ROW_HEIGHT + ROW_SPACING + EDIT_HEIGHT + EDIT_BUTTONS_HEIGHT
        } else if self.expanded == Some(entry.id) {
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
            // 条目之间首尾循环。
            (Some(i), true) => (i + 1) % positions.len(),
            (Some(i), false) => (i + positions.len() - 1) % positions.len(),
            (None, true) => 0,
            (None, false) => positions.len() - 1,
        };
        self.selected = Some(positions[index]);
        self.ensure_visible(index)
    }

    fn entry_row<'a>(&'a self, pos: usize, entry: &'a Entry) -> Element<'a, Message> {
        let t = i18n::text(self.config.lang);
        let selected = self.selected == Some(pos);
        let hovered = self.hovered == Some(pos);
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
        if self.multi {
            let name = if self.checked.contains(&entry.id) {
                "selection-checked-symbolic"
            } else {
                "selection-unchecked-symbolic"
            };
            label_items.push(state_icon(name));
        }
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
        // 多选模式下点整行是切换勾选，不再粘贴。
        let press = if self.multi {
            Message::ToggleCheck(entry.id)
        } else {
            Message::Paste(entry.id)
        };
        // 只有选中行提供可聚焦的条目按钮和下拉按钮，Tab 才不会在条目之间逐行下走。
        let label: Element<'a, Message> = if selected {
            widget::button::custom(label)
                .id(entry_button_id(entry.id))
                .class(cosmic::theme::Button::Custom {
                    active: Box::new(|focused, theme| row_button_style(theme, focused, false)),
                    disabled: Box::new(|theme| row_button_style(theme, false, false)),
                    hovered: Box::new(|focused, theme| row_button_style(theme, focused, true)),
                    pressed: Box::new(|focused, theme| row_button_style(theme, focused, true)),
                })
                .width(iced::Length::Fill)
                .padding(0)
                .on_press(press.clone())
                .into()
        } else {
            widget::mouse_area(label)
                .on_press(press)
                .on_enter(Message::Hover(pos))
                .on_exit(Message::HoverEnd)
                .into()
        };
        let chevron_name = if expanded {
            "pan-up-symbolic"
        } else {
            "pan-down-symbolic"
        };
        let chevron: Element<'a, Message> = if selected {
            widget::button::icon(widget::icon::from_name(chevron_name))
                .id(chevron_id(entry.id))
                .on_press(Message::ToggleExpand(entry.id))
                .into()
        } else {
            let icon: widget::icon::Icon = widget::icon::from_name(chevron_name).into();
            widget::mouse_area(icon)
                .on_press(Message::ToggleExpand(entry.id))
                .into()
        };
        // 多选模式下不画下拉按钮：整行点击已经是切换勾选。
        let content = if self.multi {
            widget::row::with_children(vec![label])
        } else {
            widget::row::with_children(vec![label, chevron])
        }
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
                    background: (selected || hovered).then(|| {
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

        // 展开与否都必须返回同一种控件，否则展开时整行子树重建，箭头按钮的焦点会丢，
        // 之后按 Tab 就跳回标题栏而不是进面板。
        let mut items = vec![row.into()];
        if expanded {
            let panel = widget::container(
                widget::row::with_children(vec![
                    action_cell(
                        "edit-find-symbolic",
                        t.act_search,
                        panel_id(entry.id, 0),
                        Message::SearchEntry(entry.id),
                        !entry.has_text,
                    ),
                    action_cell(
                        if entry.favorite {
                            "starred-symbolic"
                        } else {
                            "non-starred-symbolic"
                        },
                        t.act_favorite,
                        panel_id(entry.id, 1),
                        Message::ToggleFavorite(entry.id),
                        false,
                    ),
                    action_cell(
                        "edit-symbolic",
                        t.act_edit,
                        panel_id(entry.id, 2),
                        Message::OpenEdit(entry.id),
                        !entry.has_text,
                    ),
                    action_cell(
                        "pin-symbolic",
                        t.act_pin,
                        panel_id(entry.id, 3),
                        Message::TogglePin(entry.id),
                        false,
                    ),
                    action_cell(
                        "edit-delete-symbolic",
                        t.act_delete,
                        panel_id(entry.id, 4),
                        Message::DeleteEntry(entry.id),
                        false,
                    ),
                    action_cell(
                        "object-select-symbolic",
                        t.act_multi,
                        panel_id(entry.id, 5),
                        Message::ToggleMulti,
                        false,
                    ),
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
            items.push(panel.into());
        }
        if self.editing == Some(entry.id) {
            let editor = widget::text_editor::text_editor(&self.edit_content)
                .id(editor_id())
                .height(iced::Length::Fixed(EDIT_HEIGHT))
                // 带上右键菜单后 libcosmic 会多包一层状态，命名 id 的状态恢复对不上，布局时会崩。
                .context_menu(false)
                // 主题默认是直角加粗框线，这里改成和搜索框一样的圆角细线。
                .style(|theme: &cosmic::Theme, status| {
                    let mut style = <cosmic::Theme as iced::widget::text_editor::Catalog>::style(
                        theme,
                        &Default::default(),
                        status,
                    );
                    style.border.radius = theme.cosmic().corner_radii.radius_s.into();
                    style.border.width = 1.0;
                    style
                })
                .on_action(Message::EditAction);
            let buttons = widget::row::with_children(vec![
                widget::button::standard(t.edit_back)
                    .id(editor_back_id())
                    .on_press(Message::CancelEdit)
                    .into(),
                widget::Space::new().width(iced::Length::Fill).into(),
                widget::button::suggested(t.edit_save)
                    .id(editor_save_id())
                    .on_press(Message::SaveEdit)
                    .into(),
            ])
            .align_y(iced::Alignment::Center);
            let block = widget::container(
                widget::column::with_children(vec![editor.into(), buttons.into()]).spacing(4),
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
            items.push(block.into());
        }

        widget::column::with_children(items)
            .spacing(ROW_SPACING)
            .width(iced::Length::Fill)
            .into()
    }

    fn list_view(&self) -> Element<'_, Message> {
        let t = i18n::text(self.config.lang);
        let input = widget::text_input(t.search, &self.query)
            .on_input(Message::Query)
            .on_submit(|_| Message::Submit)
            // 捕获 Tab，避免 libcosmic 的全局键盘导航按控件树顺序自己走焦点。
            .on_tab(Message::Noop)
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

        let footer: Element<'_, Message> = if self.multi {
            // 多选操作条顶替「清理历史」那一行；按钮始终可聚焦，Tab 的步数才固定。
            let all_checked = !filtered.is_empty()
                && filtered
                    .iter()
                    .all(|(_, entry)| self.checked.contains(&entry.id));
            widget::row::with_children(vec![
                widget::text(i18n::fill(
                    t.multi_selected,
                    &self.checked.len().to_string(),
                ))
                .into(),
                widget::Space::new().width(iced::Length::Fill).into(),
                widget::button::standard(if all_checked {
                    t.multi_none
                } else {
                    t.multi_all
                })
                .id(multi_id(0))
                .on_press(Message::MultiSelectAll)
                .into(),
                widget::button::standard(t.multi_merge)
                    .id(multi_id(1))
                    .on_press(Message::MultiMerge)
                    .into(),
                widget::button::standard(t.act_favorite)
                    .id(multi_id(2))
                    .on_press(Message::MultiFavorite)
                    .into(),
                widget::button::destructive(t.act_delete)
                    .id(multi_id(3))
                    .on_press(Message::MultiDelete)
                    .into(),
                widget::button::text(t.multi_cancel)
                    .id(multi_id(4))
                    .on_press(Message::MultiCancel)
                    .into(),
            ])
            .align_y(iced::Alignment::Center)
            .spacing(8)
            .into()
        } else {
            widget::row::with_children(vec![
                widget::text(i18n::fill(t.records, &filtered.len().to_string())).into(),
                widget::Space::new().width(iced::Length::Fill).into(),
                widget::button::standard(t.cleanup)
                    .id(cleanup_id())
                    .on_press(Message::OpenCleanup)
                    .into(),
            ])
            .align_y(iced::Alignment::Center)
            .spacing(8)
            .into()
        };

        let header = widget::column::with_children(vec![input.into(), tabs.into()]).spacing(4);

        widget::column::with_children(vec![header.into(), scroll.into(), footer])
            .spacing(12)
            .into()
    }

    fn cleanup_view(&self) -> Element<'_, Message> {
        let t = i18n::text(self.config.lang);
        let width = iced::Length::Fill;
        let actions = widget::column::with_children(vec![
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
            widget::button::standard(t.trash_open)
                .width(width)
                .on_press(Message::OpenTrash)
                .into(),
        ])
        .spacing(12);

        widget::column::with_children(vec![
            actions.into(),
            widget::Space::new().height(iced::Length::Fill).into(),
            widget::row::with_children(vec![
                widget::Space::new().width(iced::Length::Fill).into(),
                widget::button::standard(t.back)
                    .on_press(Message::CancelCleanup)
                    .into(),
            ])
            .into(),
        ])
        .height(iced::Length::Fill)
        .into()
    }

    // 回收站：每条可恢复或彻底删除，底部可整箱清空。焦点交给原生 Tab 导航。
    fn trash_view(&self) -> Element<'_, Message> {
        let t = i18n::text(self.config.lang);
        let entries = crate::db::Db::open_default()
            .map(|db| db.list_trash(200))
            .unwrap_or_default();
        let mut list = widget::column::with_capacity(entries.len()).spacing(ROW_SPACING);
        if entries.is_empty() {
            list = list.push(widget::container(widget::text(t.trash_none)).padding(24));
        } else {
            for entry in &entries {
                let preview = if entry.files.is_empty() {
                    entry.preview.clone()
                } else {
                    file_preview(self.config.lang, &entry.files)
                };
                list = list.push(
                    widget::row::with_children(vec![
                        widget::text(preview)
                            .wrapping(Wrapping::None)
                            .ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)))
                            .width(iced::Length::Fill)
                            .into(),
                        widget::button::standard(t.trash_restore)
                            .on_press(Message::RestoreEntry(entry.id))
                            .into(),
                        widget::button::destructive(t.trash_purge)
                            .on_press(Message::PurgeEntry(entry.id))
                            .into(),
                    ])
                    .align_y(iced::Alignment::Center)
                    .spacing(8),
                );
            }
        }

        widget::column::with_children(vec![
            widget::text::title3(t.trash).into(),
            widget::scrollable(list).height(iced::Length::Fill).into(),
            widget::row::with_children(vec![
                widget::button::destructive(t.trash_empty)
                    .on_press(Message::EmptyTrash)
                    .into(),
                widget::Space::new().width(iced::Length::Fill).into(),
                widget::button::standard(t.back)
                    .on_press(Message::CancelCleanup)
                    .into(),
            ])
            .into(),
        ])
        .spacing(12)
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
            .control(self.dropdown_control(DropdownField::MaxEntries));

        let retain = widget::settings::item::builder(t.auto_clean)
            .description(t.auto_clean_desc)
            .control(self.dropdown_control(DropdownField::RetainDays));

        let trash = widget::settings::item::builder(t.trash)
            .description(t.trash_desc)
            .control(
                widget::row::with_children(vec![
                    choice(t.on.to_string(), self.config.trash, Message::SetTrash(true)),
                    choice(
                        t.off.to_string(),
                        !self.config.trash,
                        Message::SetTrash(false),
                    ),
                ])
                .spacing(4),
            );

        let trash_days = widget::settings::item::builder(t.trash_days)
            .description(t.trash_days_desc)
            .control(self.dropdown_control(DropdownField::TrashDays));

        let record_section = widget::settings::section()
            .title(t.section_record)
            .add(private)
            .add(max_entries)
            .add(retain)
            .add(trash)
            .add(trash_days);

        let language = widget::settings::item::builder(t.language)
            .description(t.language_desc)
            .control(self.dropdown_control(DropdownField::Lang));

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

#[cfg(test)]
mod tests {
    use super::{SEARCH_QUERY_CHARS, encode_query, search_query};

    #[test]
    fn search_query_collapses_whitespace_and_truncates() {
        assert_eq!(search_query("  a\n b\tc  "), "a b c");
        assert_eq!(
            search_query(&"x".repeat(500)).chars().count(),
            SEARCH_QUERY_CHARS
        );
    }

    #[test]
    fn encode_query_escapes_everything_but_unreserved() {
        assert_eq!(encode_query("a b&c=d"), "a%20b%26c%3Dd");
        assert_eq!(encode_query("a-b_c.d~e"), "a-b_c.d~e");
        assert_eq!(encode_query("剪切板"), "%E5%89%AA%E5%88%87%E6%9D%BF");
    }
}
