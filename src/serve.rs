use crate::db::Db;
use std::collections::HashMap;
use std::io::Write;
use std::os::fd::OwnedFd;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry::WlRegistry, wl_seat::WlSeat};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1},
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    zwlr_data_control_offer_v1::ZwlrDataControlOfferV1,
    zwlr_data_control_source_v1::{self, ZwlrDataControlSourceV1},
};

const SERVE_SECONDS: u64 = 60;

struct State {
    contents: HashMap<String, Vec<u8>>,
    done: bool,
}

pub fn run(id: i64) -> Result<(), String> {
    let db = Db::open_default()?;
    let contents = prepare(db.contents_all(id));
    if contents.is_empty() {
        return Err(format!("条目 {id} 没有可提供的内容"));
    }

    let conn = Connection::connect_to_env().map_err(|e| format!("连接 Wayland 失败: {e}"))?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn).map_err(|e| e.to_string())?;
    let qh = queue.handle();
    let seat: WlSeat = globals
        .bind(&qh, 1..=9, ())
        .map_err(|e| format!("绑定 wl_seat 失败: {e}"))?;
    let manager: ZwlrDataControlManagerV1 = globals
        .bind(&qh, 1..=1, ())
        .map_err(|_| "合成器不支持 zwlr_data_control_manager_v1".to_string())?;
    let device = manager.get_data_device(&seat, &qh, ());

    let source = manager.create_data_source(&qh, ());
    for mime in contents.keys() {
        source.offer(mime.clone());
    }
    device.set_selection(Some(&source));
    conn.flush().map_err(|e| e.to_string())?;

    // 目标程序可能一直不粘贴，也不能让进程永远留着。
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(SERVE_SECONDS));
        std::process::exit(0);
    });

    let mut state = State {
        contents,
        done: false,
    };
    while !state.done {
        queue
            .blocking_dispatch(&mut state)
            .map_err(|e| format!("Wayland 事件循环错误: {e}"))?;
    }
    Ok(())
}

fn prepare(raw: Vec<(String, Vec<u8>)>) -> HashMap<String, Vec<u8>> {
    raw.into_iter()
        .map(|(mime, bytes)| {
            let bytes = if mime == "x-special/gnome-copied-files" {
                as_copy(&bytes)
            } else {
                bytes
            };
            (mime, bytes)
        })
        .collect()
}

// 原始若是“剪切”，重新提供时一律改成“复制”，避免粘贴时把文件搬走。
fn as_copy(bytes: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(bytes);
    match text.split_once('\n') {
        Some((first, rest)) if first.trim() == "cut" => format!("copy\n{rest}").into_bytes(),
        _ => bytes.to_vec(),
    }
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

impl Dispatch<WlSeat, ()> for State {
    fn event(
        _state: &mut Self,
        _proxy: &WlSeat,
        _event: <WlSeat as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrDataControlManagerV1, ()> for State {
    fn event(
        _state: &mut Self,
        _proxy: &ZwlrDataControlManagerV1,
        _event: <ZwlrDataControlManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrDataControlDeviceV1, ()> for State {
    fn event(
        state: &mut Self,
        _proxy: &ZwlrDataControlDeviceV1,
        event: zwlr_data_control_device_v1::Event,
        _: &(),
        _: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let zwlr_data_control_device_v1::Event::Finished = event {
            state.done = true;
        }
    }

    wayland_client::event_created_child!(State, ZwlrDataControlDeviceV1, [
        zwlr_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ZwlrDataControlOfferV1, ()),
    ]);
}

impl Dispatch<ZwlrDataControlOfferV1, ()> for State {
    fn event(
        _state: &mut Self,
        _proxy: &ZwlrDataControlOfferV1,
        _event: <ZwlrDataControlOfferV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrDataControlSourceV1, ()> for State {
    fn event(
        state: &mut Self,
        _proxy: &ZwlrDataControlSourceV1,
        event: zwlr_data_control_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_data_control_source_v1::Event::Send { mime_type, fd } => {
                if let Some(bytes) = state.contents.get(&mime_type) {
                    write_all(fd, bytes);
                }
            }
            zwlr_data_control_source_v1::Event::Cancelled => state.done = true,
            _ => {}
        }
    }
}

fn write_all(fd: OwnedFd, bytes: &[u8]) {
    let mut file = std::fs::File::from(fd);
    let _ = file.write_all(bytes);
    let _ = file.flush();
}
