use crate::{connection::Connection, relay};
use futures_util::{SinkExt, StreamExt};
use std::time::Duration;
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{Error, Message, protocol::WebSocketConfig},
};

pub struct DaemonSocket {
    socket: relay::Socket,
    channel: Option<relay::Channel>,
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
        let (mut socket, _) = tokio::time::timeout(
            Duration::from_secs(12),
            connect_async_with_config(connection.url.as_str(), Some(config), true),
        )
        .await
        .map_err(|_| "Connection timed out")?
        .map_err(|error| {
            if connection.relay.is_some() {
                "Could not connect to the Paseo relay".to_owned()
            } else {
                error.to_string()
            }
        })?;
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
        Ok((Self { socket, channel }, password))
    }

    pub async fn send(&mut self, frame: Message) -> Result<(), Error> {
        let frame = match (&mut self.channel, frame) {
            (Some(channel), Message::Text(text)) => {
                channel.send(text.to_string()).map_err(wire_error)?
            }
            (_, frame) => frame,
        };
        self.socket.send(frame).await
    }

    pub async fn next(&mut self) -> Option<Result<Message, Error>> {
        loop {
            let frame = match self.socket.next().await? {
                Ok(frame) => frame,
                Err(error) => return Some(Err(error)),
            };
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
