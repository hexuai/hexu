//! Desktop notifications for agents that finished, failed or wait for an answer.

use crate::client::DaemonEvent;
use crossbeam_channel::Sender;

/// What a notification says, and the agent it opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alert {
    pub agent_id: String,
    pub title: String,
    pub body: String,
}

/// Shows an alert, in place of an earlier one of the same agent. A click on it comes back as
/// [`DaemonEvent::AlertOpened`].
pub fn show(alert: Alert, tx: &Sender<DaemonEvent>, ctx: &egui::Context) {
    imp::show(alert, tx.clone(), ctx.clone());
}

/// Takes the alert of an agent away again, if it has one.
pub fn dismiss(agent_id: &str) {
    imp::dismiss(agent_id.to_owned());
}

/// The body with the characters that notification markup gives a meaning.
#[cfg_attr(not(target_os = "linux"), expect(dead_code, reason = "only the Linux part uses it"))]
fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{Alert, escape};
    use crate::client::DaemonEvent;
    use crossbeam_channel::Sender;
    use std::collections::HashMap;
    use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
    use zbus::blocking::{Connection, MessageIterator};
    use zbus::zvariant::Value;
    use zbus::{MatchRule, message};

    const NAME: &str = "org.freedesktop.Notifications";
    const PATH: &str = "/org/freedesktop/Notifications";

    struct Bus {
        conn: Connection,
        /// The number of the notification of each agent. Held while one is sent, so that a second
        /// alert of the same agent replaces the first.
        shown: Mutex<HashMap<String, u32>>,
    }

    static BUS: OnceLock<Option<Bus>> = OnceLock::new();

    fn lock(shown: &Mutex<HashMap<String, u32>>) -> MutexGuard<'_, HashMap<String, u32>> {
        shown.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn show(alert: Alert, tx: Sender<DaemonEvent>, ctx: egui::Context) {
        in_background(move || {
            let bus = BUS.get_or_init(|| {
                let bus = connect().inspect_err(|err| log::warn!("no desktop notifications: {err}")).ok()?;
                let conn = bus.conn.clone();
                in_background(move || {
                    if let Err(err) = listen(&conn, &tx, &ctx) {
                        log::warn!("stopped listening for clicks on notifications: {err}");
                    }
                });
                Some(bus)
            });
            if let Some(bus) = bus
                && let Err(err) = bus.notify(&alert)
            {
                log::warn!("notification not shown: {err}");
            }
        });
    }

    pub fn dismiss(agent_id: String) {
        // Without a connection there is nothing to take away.
        let Some(Some(bus)) = BUS.get() else {
            return;
        };
        in_background(move || {
            let id = lock(&bus.shown).remove(&agent_id);
            if let Some(id) = id {
                let _ = bus.conn.call_method(Some(NAME), PATH, Some(NAME), "CloseNotification", &id);
            }
        });
    }

    /// The bus may take its time to answer, which neither a frame nor the connection waits for.
    fn in_background(work: impl FnOnce() + Send + 'static) {
        let spawned = std::thread::Builder::new().name("alerts".into()).spawn(work);
        if let Err(err) = spawned {
            log::warn!("no thread for notifications: {err}");
        }
    }

    fn connect() -> zbus::Result<Bus> {
        Ok(Bus {
            conn: Connection::session()?,
            shown: Mutex::default(),
        })
    }

    impl Bus {
        fn notify(&self, alert: &Alert) -> zbus::Result<()> {
            let mut shown = lock(&self.shown);
            let replaces = shown.get(&alert.agent_id).copied().unwrap_or(0);
            let hints = HashMap::from([
                ("desktop-entry", Value::from("tpui")),
                ("category", Value::from("im.received")),
            ]);
            let actions = ["default", "Open"];
            let body = escape(&alert.body);
            let args = (
                "TurboPaseo", replaces, "tpui", alert.title.as_str(), body.as_str(), &actions[..], hints, -1,
            );
            let reply = self.conn.call_method(Some(NAME), PATH, Some(NAME), "Notify", &args)?;
            let id: u32 = reply.body().deserialize()?;
            shown.insert(alert.agent_id.clone(), id);
            Ok(())
        }
    }

    /// Reports the notifications that were clicked, until the bus goes away.
    fn listen(conn: &Connection, tx: &Sender<DaemonEvent>, ctx: &egui::Context) -> zbus::Result<()> {
        let rule = MatchRule::builder()
            .msg_type(message::Type::Signal)
            .interface(NAME)?
            .path(PATH)?
            .build();
        // A token that lets the window come to the front, which arrives before the click it is for.
        let mut token: Option<(u32, String)> = None;
        for msg in MessageIterator::for_match_rule(rule, conn, None)? {
            let msg = msg?;
            let (header, body) = (msg.header(), msg.body());
            let member = header.member().map(|name| name.as_str());
            match member {
                Some("ActivationToken") => token = body.deserialize().ok(),
                Some("ActionInvoked") => {
                    let Ok((id, _)) = body.deserialize::<(u32, String)>() else {
                        continue;
                    };
                    let Some(agent_id) = forget(id) else {
                        continue;
                    };
                    let token = token.take().filter(|(of, _)| *of == id).map(|(_, token)| token);
                    let _ = tx.send(DaemonEvent::AlertOpened { agent_id, token });
                    ctx.request_repaint();
                }
                Some("NotificationClosed") => {
                    if let Ok((id, _)) = body.deserialize::<(u32, u32)>() {
                        forget(id);
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Drops a notification and returns the agent it was about, `None` if it is not one of ours.
    fn forget(id: u32) -> Option<String> {
        let bus = BUS.get()?.as_ref()?;
        let mut shown = lock(&bus.shown);
        let agent_id = shown.iter().find(|(_, of)| **of == id).map(|(agent, _)| agent.clone())?;
        shown.remove(&agent_id);
        Some(agent_id)
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use super::Alert;
    use crate::client::DaemonEvent;
    use crossbeam_channel::Sender;

    pub fn show(_: Alert, _: Sender<DaemonEvent>, _: egui::Context) {}

    pub fn dismiss(_: String) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_in_a_reply_stays_text() {
        assert_eq!(escape("a < b && <b>c</b>"), "a &lt; b &amp;&amp; &lt;b&gt;c&lt;/b&gt;");
    }
}
