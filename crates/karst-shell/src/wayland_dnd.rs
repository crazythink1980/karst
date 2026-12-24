//! Wayland 原生拖放桥接。
//!
//! winit 0.30.x 的 Wayland 后端不派发 `WindowEvent::DroppedFile`（仅 X11/Windows/macOS 支持），
//! 因此这里通过 `RawWindowHandle::Wayland` 的 `wl_display` 创建一个“外部显示”连接（guest 模式），
//! 复用 winit 的 libwayland 连接建立 `wl_data_device`，在 `about_to_wait` 中派发自己的事件队列。
//!
//! 收到 `text/uri-list` 后，在后台线程读取 fd 并解析为本地路径，经 `ShellEvent::DroppedFiles`
//! 唤醒 shell，再注入为 egui 的 `RawInput.dropped_files`，复用 `karst-ui` 已有的拖放处理逻辑。

use std::io::Read;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use wayland_backend::client::Backend;
use wayland_client::protocol::{
    wl_data_device,
    wl_data_device_manager::{DndAction, WlDataDeviceManager},
    wl_data_offer::{self, WlDataOffer},
    wl_registry,
    wl_seat::WlSeat,
};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop, event_created_child,
};
use winit::event_loop::EventLoopProxy;
use winit::raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};

use crate::shell::ShellEvent;

/// Wayland 拖放接收端。
pub(crate) struct WaylandDnd {
    conn: Connection,
    queue: EventQueue<DndState>,
    state: DndState,
}

impl WaylandDnd {
    /// 从 winit 窗口的 Wayland 显示句柄创建拖放接收端；非 Wayland 窗口返回 `None`。
    pub(crate) fn new(
        window: &winit::window::Window,
        proxy: EventLoopProxy<ShellEvent>,
    ) -> Option<Self> {
        let window_handle = window.window_handle().ok()?.as_raw();
        if !matches!(window_handle, RawWindowHandle::Wayland(_)) {
            return None;
        }
        let display_handle = window.display_handle().ok()?.as_raw();
        let RawDisplayHandle::Wayland(display_handle) = display_handle else {
            return None;
        };
        // SAFETY: window 拥有 wl_display，且 Shell 中 WindowRuntime 在 WaylandDnd 之后才销毁；
        // from_foreign_display 不会关闭外部显示连接。
        let backend =
            unsafe { Backend::from_foreign_display(display_handle.display.as_ptr().cast()) };
        let conn = Connection::from_backend(backend);
        let queue = conn.new_event_queue::<DndState>();
        let qh = queue.handle();
        let state = DndState {
            proxy,
            manager: None,
            seat: None,
            data_device: None,
            drag_offer: None,
            drag_serial: 0,
        };
        conn.display().get_registry(&qh, ());
        let _ = conn.flush();
        Some(Self { conn, queue, state })
    }

    /// 派发队列中已到达的 Wayland 事件并刷新请求（由主事件循环周期性调用）。
    pub(crate) fn dispatch(&mut self) {
        let _ = self.queue.dispatch_pending(&mut self.state);
        let _ = self.conn.flush();
    }
}

/// 每个 `wl_data_offer` 的 MIME 列表（服务端通过 `offer` 事件逐个通告）。
#[derive(Default)]
struct OfferData {
    mimes: Mutex<Vec<String>>,
}

struct DndState {
    proxy: EventLoopProxy<ShellEvent>,
    manager: Option<WlDataDeviceManager>,
    seat: Option<WlSeat>,
    data_device: Option<wl_data_device::WlDataDevice>,
    drag_offer: Option<WlDataOffer>,
    drag_serial: u32,
}

impl DndState {
    fn try_init_device(&mut self, qh: &QueueHandle<Self>) {
        if self.data_device.is_some() {
            return;
        }
        let (Some(manager), Some(seat)) = (self.manager.clone(), self.seat.clone()) else {
            return;
        };
        self.data_device = Some(manager.get_data_device(&seat, qh, ()));
        eprintln!("karst-shell: Wayland 拖放接收端已就绪");
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for DndState {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _data: &(),
        _conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        else {
            return;
        };
        match interface.as_str() {
            "wl_seat" if state.seat.is_none() => {
                state.seat = Some(registry.bind::<WlSeat, _, _>(name, version.min(1), qh, ()));
                state.try_init_device(qh);
            }
            "wl_data_device_manager" if state.manager.is_none() => {
                state.manager =
                    Some(registry.bind::<WlDataDeviceManager, _, _>(name, version.min(3), qh, ()));
                state.try_init_device(qh);
            }
            _ => {}
        }
    }
}

delegate_noop!(DndState: ignore WlSeat);
delegate_noop!(DndState: ignore WlDataDeviceManager);

impl Dispatch<WlDataOffer, OfferData> for DndState {
    fn event(
        _state: &mut Self,
        _offer: &WlDataOffer,
        event: wl_data_offer::Event,
        data: &OfferData,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let wl_data_offer::Event::Offer { mime_type } = event {
            if let Ok(mut mimes) = data.mimes.lock() {
                mimes.push(mime_type);
            }
        }
    }
}

fn pick_mime(mimes: &[String]) -> Option<&str> {
    mimes
        .iter()
        .find(|mime| mime.as_str() == "text/uri-list")
        .map(String::as_str)
}

impl Dispatch<wl_data_device::WlDataDevice, ()> for DndState {
    event_created_child!(DndState, wl_data_device::WlDataDevice, [
        0 => (WlDataOffer, OfferData::default())
    ]);

    fn event(
        state: &mut Self,
        _device: &wl_data_device::WlDataDevice,
        event: wl_data_device::Event,
        _data: &(),
        conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::Enter { serial, id, .. } => {
                if let Some(offer) = state.drag_offer.take() {
                    offer.destroy();
                }
                let Some(offer) = id else {
                    return;
                };
                let mimes = offer
                    .data::<OfferData>()
                    .map(|data| data.mimes.lock().map(|m| m.clone()).unwrap_or_default())
                    .unwrap_or_default();
                if let Some(mime) = pick_mime(&mimes) {
                    offer.accept(serial, Some(mime.to_owned()));
                    if offer.version() >= 3 {
                        offer.set_actions(DndAction::Copy, DndAction::Copy);
                    }
                    state.drag_serial = serial;
                    state.drag_offer = Some(offer);
                } else {
                    offer.accept(serial, None);
                    offer.destroy();
                }
            }
            wl_data_device::Event::Leave => {
                if let Some(offer) = state.drag_offer.take() {
                    offer.destroy();
                }
            }
            wl_data_device::Event::Drop => {
                let Some(offer) = state.drag_offer.take() else {
                    return;
                };
                let mimes = offer
                    .data::<OfferData>()
                    .map(|data| data.mimes.lock().map(|m| m.clone()).unwrap_or_default())
                    .unwrap_or_default();
                let Some(mime) = pick_mime(&mimes).map(str::to_owned) else {
                    offer.destroy();
                    return;
                };
                offer.accept(state.drag_serial, Some(mime.clone()));
                if offer.version() >= 3 {
                    offer.set_actions(DndAction::Copy, DndAction::Copy);
                }
                let Ok((read_end, write_end)) = UnixStream::pair() else {
                    offer.destroy();
                    return;
                };
                offer.receive(mime, write_end.as_fd());
                drop(write_end);
                if offer.version() >= 3 {
                    offer.finish();
                }
                offer.destroy();
                let _ = conn.flush();
                spawn_uri_reader(read_end, state.proxy.clone());
            }
            _ => {}
        }
    }
}

fn spawn_uri_reader(stream: UnixStream, proxy: EventLoopProxy<ShellEvent>) {
    std::thread::spawn(move || {
        let mut stream = stream;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
        let mut bytes = Vec::new();
        if stream.read_to_end(&mut bytes).is_err() && bytes.is_empty() {
            return;
        }
        let text = String::from_utf8_lossy(&bytes);
        let paths = parse_uri_list(&text);
        if !paths.is_empty() {
            let _ = proxy.send_event(ShellEvent::DroppedFiles(paths));
        }
    });
}

/// 解析 `text/uri-list`（RFC 2483）：每行一个 `file://` URI，忽略空行与 `#` 注释。
pub(crate) fn parse_uri_list(text: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim_end_matches('\r').trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some(rest) = line.strip_prefix("file://") else {
            continue;
        };
        // `file:///path`、`file://localhost/path`、`file://host/path` 均取路径部分。
        let path_part = if let Some(path) = rest.strip_prefix("localhost/") {
            format!("/{path}")
        } else if rest.starts_with('/') {
            rest.to_owned()
        } else if let Some(slash) = rest.find('/') {
            rest[slash..].to_owned()
        } else {
            continue;
        };
        let decoded = percent_decode(&path_part);
        if !decoded.is_empty() {
            paths.push(PathBuf::from(decoded));
        }
    }
    paths
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(high), Some(low)) = (hex_value(bytes[i + 1]), hex_value(bytes[i + 2]))
        {
            out.push((high << 4) | low);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_file_uri_list_with_comments_and_percent_encoding() {
        let text = "# comment\r\nfile:///tmp/a.png\r\nfile://localhost/tmp/b%20c.png\r\nhttps://example.com/x\r\n";
        let paths = parse_uri_list(text);
        assert_eq!(
            paths,
            vec![PathBuf::from("/tmp/a.png"), PathBuf::from("/tmp/b c.png")]
        );
    }

    #[test]
    fn picks_only_uri_list_mime() {
        let mimes = vec![
            "text/plain;charset=utf-8".to_owned(),
            "text/uri-list".to_owned(),
        ];
        assert_eq!(pick_mime(&mimes), Some("text/uri-list"));
        assert_eq!(pick_mime(&["text/plain".to_owned()]), None);
    }
}
