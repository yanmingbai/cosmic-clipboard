use crate::db::Db;
use std::collections::HashMap;
use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_callback::WlCallback, wl_registry::WlRegistry, wl_seat::WlSeat};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1},
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    zwlr_data_control_offer_v1::{self, ZwlrDataControlOfferV1},
};

const MAX_BYTES: usize = 32 * 1024 * 1024;

struct State {
    db: Db,
    offers: HashMap<ZwlrDataControlOfferV1, Vec<String>>,
}

pub fn run() -> Result<(), String> {
    let mut db = Db::open_default()?;
    let config = crate::config::load();
    if config.retain_days > 0 {
        db.retain(config.retain_days);
    }
    db.prune(config.max_entries);
    // 回收站里的条目只按自己的保留期清理，不受开关影响。
    db.purge_trash(config.trash_days);
    let conn = Connection::connect_to_env().map_err(|e| format!("连接 Wayland 失败: {e}"))?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn).map_err(|e| e.to_string())?;
    let qh = queue.handle();
    let seat: WlSeat = globals
        .bind(&qh, 1..=9, ())
        .map_err(|e| format!("绑定 wl_seat 失败: {e}"))?;
    let manager: ZwlrDataControlManagerV1 = globals.bind(&qh, 1..=1, ()).map_err(|_| {
        "合成器不支持 zwlr_data_control_manager_v1（需要 COSMIC/wlroots 系合成器）".to_string()
    })?;
    let _device = manager.get_data_device(&seat, &qh, ());
    conn.flush().map_err(|e| e.to_string())?;
    let mut state = State {
        db,
        offers: HashMap::new(),
    };
    loop {
        queue
            .blocking_dispatch(&mut state)
            .map_err(|e| format!("Wayland 事件循环错误: {e}"))?;
    }
}

fn canonical(mime: &str) -> Option<&'static str> {
    let base = mime.split(';').next().unwrap_or(mime).trim();
    match base {
        "text/plain" | "UTF8_STRING" | "TEXT" | "STRING" => Some("text/plain"),
        "text/html" => Some("text/html"),
        "text/uri-list" => Some("text/uri-list"),
        "x-special/gnome-copied-files" => Some("x-special/gnome-copied-files"),
        "image/png" => Some("image/png"),
        "image/jpeg" => Some("image/jpeg"),
        "image/gif" => Some("image/gif"),
        "image/webp" => Some("image/webp"),
        "image/bmp" => Some("image/bmp"),
        _ => None,
    }
}

fn read_all(fd: &OwnedFd) -> Vec<u8> {
    use std::os::fd::AsRawFd;
    let raw = fd.as_raw_fd();
    let mut out = Vec::new();
    let mut buf = vec![0u8; 65536];
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let remain = deadline.saturating_duration_since(std::time::Instant::now());
        if remain.is_zero() {
            break;
        }
        let mut pfd = libc::pollfd {
            fd: raw,
            events: libc::POLLIN,
            revents: 0,
        };
        let rc = unsafe { libc::poll(&mut pfd, 1, remain.as_millis() as libc::c_int) };
        if rc <= 0 {
            break;
        }
        let n = unsafe { libc::read(raw, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
        if n <= 0 {
            break;
        }
        out.extend_from_slice(&buf[..n as usize]);
        if out.len() > MAX_BYTES {
            break;
        }
    }
    out
}

fn receive_mime(conn: &Connection, offer: &ZwlrDataControlOfferV1, mime: &str) -> Option<Vec<u8>> {
    let mut fds = [0i32; 2];
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return None;
    }
    let read_fd = unsafe { OwnedFd::from_raw_fd(fds[0]) };
    let write_fd = unsafe { OwnedFd::from_raw_fd(fds[1]) };
    offer.receive(mime.to_string(), write_fd.as_fd());
    drop(write_fd);
    conn.flush().ok()?;
    let data = read_all(&read_fd);
    if data.is_empty() { None } else { Some(data) }
}

fn collect_contents(
    conn: &Connection,
    offer: &ZwlrDataControlOfferV1,
    offered: &[String],
) -> Vec<(String, Vec<u8>)> {
    let mut contents: Vec<(String, Vec<u8>)> = Vec::new();
    let mut seen: Vec<&'static str> = Vec::new();
    for mime in offered {
        let Some(canon) = canonical(mime) else {
            continue;
        };
        if seen.contains(&canon) {
            continue;
        }
        seen.push(canon);
        if let Some(data) = receive_mime(conn, offer, mime) {
            contents.push((canon.to_string(), data));
        }
    }
    contents
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _state: &mut Self,
        _proxy: &WlRegistry,
        _event: <WlRegistry as Proxy>::Event,
        _data: &GlobalListContents,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlCallback, ()> for State {
    fn event(
        _state: &mut Self,
        _proxy: &WlCallback,
        _event: <WlCallback as Proxy>::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(
        _state: &mut Self,
        _proxy: &WlSeat,
        _event: <WlSeat as Proxy>::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrDataControlManagerV1, ()> for State {
    fn event(
        _state: &mut Self,
        _proxy: &ZwlrDataControlManagerV1,
        _event: <ZwlrDataControlManagerV1 as Proxy>::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrDataControlDeviceV1, ()> for State {
    fn event(
        state: &mut Self,
        _proxy: &ZwlrDataControlDeviceV1,
        event: <ZwlrDataControlDeviceV1 as Proxy>::Event,
        _data: &(),
        conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_data_control_device_v1::Event::DataOffer { id } => {
                state.offers.insert(id, Vec::new());
            }
            zwlr_data_control_device_v1::Event::Selection { id } => {
                // Offers other than the new selection are inert; release them.
                // 键是 Wayland 对象 ID，带内部可变性，但作为键不会被改。
                #[allow(clippy::mutable_key_type)]
                let mut offers = std::mem::take(&mut state.offers);
                let selected = id.as_ref().and_then(|offer| offers.remove(offer));
                for (offer, _) in offers {
                    offer.destroy();
                }
                let Some((offer, offered)) = id.zip(selected) else {
                    return;
                };
                let sensitive = offered
                    .iter()
                    .any(|m| m.to_lowercase().contains("passwordmanagerhint"));
                if !sensitive && !crate::config::private_mode() {
                    let contents = collect_contents(conn, &offer, &offered);
                    if !contents.is_empty() {
                        state.db.insert_entry(contents);
                        let config = crate::config::load();
                        if config.retain_days > 0 {
                            state.db.retain(config.retain_days);
                        }
                        state.db.prune(config.max_entries);
                        state.db.purge_trash(config.trash_days);
                    }
                }
                offer.destroy();
            }
            _ => {}
        }
    }

    wayland_client::event_created_child!(State, ZwlrDataControlDeviceV1, [
        zwlr_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ZwlrDataControlOfferV1, ()),
    ]);
}

impl Dispatch<ZwlrDataControlOfferV1, ()> for State {
    fn event(
        state: &mut Self,
        proxy: &ZwlrDataControlOfferV1,
        event: <ZwlrDataControlOfferV1 as Proxy>::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let zwlr_data_control_offer_v1::Event::Offer { mime_type } = event {
            state
                .offers
                .entry(proxy.clone())
                .or_default()
                .push(mime_type);
        }
    }
}
