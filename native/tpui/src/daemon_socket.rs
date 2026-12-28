use crate::{
    connection::Connection,
    relay,
    turbopaseo::{
        TpInboundMessage, TurbopaseoClientSession, wire_telemetry_record_decode,
        wire_telemetry_record_rx, wire_telemetry_record_tx, wire_telemetry_reset,
        wire_telemetry_set_version,
    },
};
use futures_util::{SinkExt, StreamExt};
use std::time::Instant;
use tokio_tungstenite::tungstenite::{Error, Message, protocol::WebSocketConfig};

pub struct DaemonSocket {
    socket: relay::Socket,
    channel: Option<relay::Channel>,
    tp: Option<TurbopaseoClientSession>,
}

impl DaemonSocket {
    pub async fn connect(
        input: &str,
        password: Option<&str>,
    ) -> Result<(Self, Option<String>), String> {
        let connection = Connection::parse(input)?;
        let max = if connection.relay.is_some() {
            relay::MAX_MESSAGE
        } else {
            128 * 1024 * 1024
        };
        let config = WebSocketConfig::default()
            .max_message_size(Some(max))
            .max_frame_size(Some(max));
        let mut socket = connection.open_socket(Some(config), true).await?;
        let (channel, link_password) = match connection.relay {
            Some(relay) => (
                Some(relay::Channel::open(&mut socket, &relay.key).await?),
                relay.password,
            ),
            None => (None, None),
        };
        let password = password
            .filter(|pw| !pw.is_empty())
            .map(str::to_owned)
            .or(link_password);
        wire_telemetry_reset();
        Ok((Self { socket, channel, tp: None }, password))
    }

    pub fn enable_turbopaseo(&mut self, version: u8) {
        if version > 0 && self.tp.is_none() {
            let session = TurbopaseoClientSession::with_version(version);
            let actual = session.version();
            self.tp = Some(session);
            wire_telemetry_set_version(actual);
        }
    }

    pub fn is_turbopaseo(&self) -> bool {
        self.tp.is_some()
    }

    pub fn tp_mut(&mut self) -> Option<&mut TurbopaseoClientSession> {
        self.tp.as_mut()
    }

    pub fn decode_tp_frame(
        &mut self,
        frame: &[u8],
        out: &mut Vec<TpInboundMessage>,
    ) -> Result<(), &'static str> {
        let Some(tp) = self.tp.as_mut() else {
            return Err("turbopaseo not enabled");
        };
        let before = out.len();
        let t0 = Instant::now();
        let res = tp.decode_frame(frame, out);
        if res.is_ok() {
            let count = out.len().saturating_sub(before);
            wire_telemetry_record_decode(count, t0.elapsed().as_nanos() as u64);
        }
        res
    }

    pub async fn send_json(&mut self, text: String) -> Result<(), Error> {
        if let Some(tp) = self.tp.as_mut()
            && let Some(bytes) = tp.encode_json_request(&text)
        {
            return self.send(Message::Binary(bytes.into())).await;
        }
        self.send(Message::Text(text.into())).await
    }

    pub async fn send_json_batch(&mut self, messages: &[String]) -> Result<(), Error> {
        if messages.is_empty() {
            return Ok(());
        }
        if let Some(tp) = self.tp.as_mut()
            && let Some(bytes) = tp.encode_json_batch(messages)
        {
            return self.send(Message::Binary(bytes.into())).await;
        }
        for msg in messages {
            self.send(Message::Text(msg.clone().into())).await?;
        }
        Ok(())
    }

    pub async fn send(&mut self, frame: Message) -> Result<(), Error> {
        let frame = match (&mut self.channel, frame) {
            (Some(channel), Message::Text(text)) => {
                channel.send(text.to_string()).map_err(wire_error)?
            }
            (Some(channel), Message::Binary(bytes)) => {
                channel.send_binary(&bytes).map_err(wire_error)?
            }
            (_, frame) => frame,
        };
        let wire_len = match &frame {
            Message::Text(t) => t.len(),
            Message::Binary(b) => b.len(),
            _ => 0,
        };
        if wire_len > 0 {
            wire_telemetry_record_tx(wire_len);
        }
        self.socket.send(frame).await
    }

    pub async fn next(&mut self) -> Option<Result<Message, Error>> {
        loop {
            let frame = match self.socket.next().await? {
                Ok(frame) => frame,
                Err(error) => return Some(Err(error)),
            };
            let wire_len = match &frame {
                Message::Text(t) => t.len(),
                Message::Binary(b) => b.len(),
                _ => 0,
            };
            if wire_len > 0 {
                wire_telemetry_record_rx(wire_len);
            }
            let Some(channel) = &mut self.channel else {
                return Some(Ok(frame));
            };
            match channel.receive(frame) {
                Ok(Some(frame)) => return Some(Ok(frame)),
                Ok(None) => continue,
                Err(reason) => return Some(Err(wire_error(reason))),
            }
        }
    }

    pub async fn close(&mut self) -> Result<(), Error> {
        self.socket.close(None).await
    }
}

fn wire_error(reason: &'static str) -> Error {
    Error::Io(std::io::Error::other(reason))
}
