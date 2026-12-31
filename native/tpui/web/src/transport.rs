//! Browser WebSocket transport (`web_sys::WebSocket` on `wasm32`, in-memory mock on host).

use std::collections::VecDeque;

/// Events delivered from the underlying WebSocket transport to `TpuiWebApp`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransportEvent {
    Open,
    Message(String),
    Closed { code: u16, reason: String },
    Error(String),
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::TransportEvent;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;
    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;
    use web_sys::{CloseEvent, ErrorEvent, MessageEvent, WebSocket};

    struct ActiveSocket {
        socket: WebSocket,
        _onopen: Closure<dyn FnMut()>,
        _onmessage: Closure<dyn FnMut(MessageEvent)>,
        _onerror: Closure<dyn FnMut(ErrorEvent)>,
        _onclose: Closure<dyn FnMut(CloseEvent)>,
    }

    impl ActiveSocket {
        fn teardown(self, close_socket: bool) {
            self.socket.set_onopen(None);
            self.socket.set_onmessage(None);
            self.socket.set_onerror(None);
            self.socket.set_onclose(None);
            if close_socket {
                let _ = self.socket.close_with_code_and_reason(1000, "manual");
            }
        }
    }

    pub struct WebSocketTransport {
        active: Option<ActiveSocket>,
        inbox: Rc<RefCell<VecDeque<(u64, TransportEvent)>>>,
        generation: u64,
    }

    impl Default for WebSocketTransport {
        fn default() -> Self {
            Self {
                active: None,
                inbox: Rc::new(RefCell::new(VecDeque::new())),
                generation: 0,
            }
        }
    }

    impl WebSocketTransport {
        pub fn connect(&mut self, url: &str, ctx: &egui::Context) -> Result<(), String> {
            self.disconnect();
            self.generation = self.generation.wrapping_add(1);
            let generation = self.generation;

            let socket = WebSocket::new(url)
                .map_err(|err| format!("Failed to open WebSocket: {}", js_error_string(&err)))?;
            socket.set_binary_type(web_sys::BinaryType::Arraybuffer);

            let inbox_open = Rc::clone(&self.inbox);
            let ctx_open = ctx.clone();
            let onopen = Closure::wrap(Box::new(move || {
                inbox_open
                    .borrow_mut()
                    .push_back((generation, TransportEvent::Open));
                ctx_open.request_repaint();
            }) as Box<dyn FnMut()>);

            let inbox_msg = Rc::clone(&self.inbox);
            let ctx_msg = ctx.clone();
            let onmessage = Closure::wrap(Box::new(move |event: MessageEvent| {
                if let Some(text) = event.data().as_string() {
                    inbox_msg
                        .borrow_mut()
                        .push_back((generation, TransportEvent::Message(text)));
                    ctx_msg.request_repaint();
                }
            }) as Box<dyn FnMut(MessageEvent)>);

            let inbox_err = Rc::clone(&self.inbox);
            let ctx_err = ctx.clone();
            let onerror = Closure::wrap(Box::new(move |event: ErrorEvent| {
                let msg = event.message();
                let detail = if msg.trim().is_empty() {
                    "WebSocket connection error.".to_owned()
                } else {
                    msg
                };
                inbox_err
                    .borrow_mut()
                    .push_back((generation, TransportEvent::Error(detail)));
                ctx_err.request_repaint();
            }) as Box<dyn FnMut(ErrorEvent)>);

            let inbox_close = Rc::clone(&self.inbox);
            let ctx_close = ctx.clone();
            let onclose = Closure::wrap(Box::new(move |event: CloseEvent| {
                inbox_close.borrow_mut().push_back((
                    generation,
                    TransportEvent::Closed {
                        code: event.code(),
                        reason: event.reason(),
                    },
                ));
                ctx_close.request_repaint();
            }) as Box<dyn FnMut(CloseEvent)>);

            socket.set_onopen(Some(onopen.as_ref().unchecked_ref()));
            socket.set_onmessage(Some(onmessage.as_ref().unchecked_ref()));
            socket.set_onerror(Some(onerror.as_ref().unchecked_ref()));
            socket.set_onclose(Some(onclose.as_ref().unchecked_ref()));

            self.active = Some(ActiveSocket {
                socket,
                _onopen: onopen,
                _onmessage: onmessage,
                _onerror: onerror,
                _onclose: onclose,
            });
            Ok(())
        }

        pub fn disconnect(&mut self) {
            self.generation = self.generation.wrapping_add(1);
            if let Some(active) = self.active.take() {
                active.teardown(true);
            }
            self.inbox.borrow_mut().clear();
        }

        pub fn send_text(&self, text: &str) -> Result<(), String> {
            let Some(active) = self.active.as_ref() else {
                return Err("WebSocket is not connected.".into());
            };
            if active.socket.ready_state() != WebSocket::OPEN {
                return Err("WebSocket is not open.".into());
            }
            active
                .socket
                .send_with_str(text)
                .map_err(|err| format!("Failed to send frame: {}", js_error_string(&err)))
        }

        pub fn drain_events(&mut self) -> Vec<TransportEvent> {
            let current = self.generation;
            let mut out = Vec::new();
            let mut inbox = self.inbox.borrow_mut();
            while let Some((event_gen, ev)) = inbox.pop_front() {
                if event_gen == current {
                    out.push(ev);
                }
            }
            out
        }
    }

    impl Drop for WebSocketTransport {
        fn drop(&mut self) {
            if let Some(active) = self.active.take() {
                active.teardown(true);
            }
        }
    }

    fn js_error_string(value: &wasm_bindgen::JsValue) -> String {
        value
            .as_string()
            .unwrap_or_else(|| format!("{value:?}"))
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::TransportEvent;
    use std::collections::VecDeque;

    /// In-memory transport stub for host unit tests.
    #[derive(Default)]
    pub struct WebSocketTransport {
        pub connected_url: Option<String>,
        pub sent_frames: Vec<String>,
        inbox: VecDeque<TransportEvent>,
        pub fail_sends: bool,
    }

    impl WebSocketTransport {
        pub fn connect(&mut self, url: &str, _ctx: &egui::Context) -> Result<(), String> {
            self.connected_url = Some(url.to_owned());
            self.inbox.clear();
            Ok(())
        }

        pub fn disconnect(&mut self) {
            self.connected_url = None;
            self.inbox.clear();
        }

        pub fn send_text(&mut self, text: &str) -> Result<(), String> {
            if self.fail_sends || self.connected_url.is_none() {
                return Err("Mock transport disconnected.".into());
            }
            self.sent_frames.push(text.to_owned());
            Ok(())
        }

        pub fn push_event(&mut self, event: TransportEvent) {
            self.inbox.push_back(event);
        }

        pub fn drain_events(&mut self) -> Vec<TransportEvent> {
            self.inbox.drain(..).collect()
        }
    }
}

pub use imp::WebSocketTransport;

#[allow(dead_code)]
fn _assert_vecdeque_used(_: VecDeque<TransportEvent>) {}
