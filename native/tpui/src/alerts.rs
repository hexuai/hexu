//! Desktop notifications of agents that finished, failed or wait for an answer, and of plugins.

use crate::client::DaemonEvent;
use crossbeam_channel::Sender;

/// Whether this build can show notifications.
pub const SUPPORTED: bool = cfg!(target_os = "linux");

/// What a click on a notification opens. All of them bring the window to the front.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AlertTarget {
    Window,
    Agent(String),
    Workspace(String),
    /// A case of Bug reports.
    BugReport(String),
    /// A terminal tab whose command completed.
    Terminal(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alert {
    /// A later alert with the same ID takes the place of this one. The ID of the agent, if it is
    /// about one.
    pub id: String,
    pub target: AlertTarget,
    pub title: String,
    pub body: String,
    pub sound: bool,
}

/// Shows an alert. A click on it comes back as [`DaemonEvent::AlertOpened`].
pub fn show(alert: Alert, tx: &Sender<DaemonEvent>, ctx: &egui::Context) {
    if cfg!(test) {
        return;
    }
    imp::show(alert, tx.clone(), ctx.clone());
}

/// Takes the alert with this ID away again, if it is still there.
pub fn dismiss(id: &str) {
    if cfg!(test) {
        return;
    }
    imp::dismiss(id.to_owned());
}

/// The body with the characters that notification markup gives a meaning.
#[cfg_attr(not(target_os = "linux"), expect(dead_code, reason = "only the Linux part uses it"))]
fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{Alert, AlertTarget, escape};
    use crate::client::DaemonEvent;
    use crossbeam_channel::Sender;
    use std::collections::HashMap;
    use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
    use zbus::blocking::{Connection, MessageIterator};
    use zbus::zvariant::Value;
    use zbus::{MatchRule, message};

    const NAME: &str = "org.freedesktop.Notifications";
    const PATH: &str = "/org/freedesktop/Notifications";

    type Shown = HashMap<String, (u32, AlertTarget)>;

    struct Bus {
        conn: Connection,
        /// The number of the notification of each alert, and what it opens. Held while one is sent,
        /// so that a second alert with the same ID replaces the first.
        shown: Mutex<Shown>,
    }

    static BUS: OnceLock<Option<Bus>> = OnceLock::new();

    fn lock(shown: &Mutex<Shown>) -> MutexGuard<'_, Shown> {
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

    pub fn dismiss(alert_id: String) {
        // Without a connection there is nothing to take away.
        let Some(Some(bus)) = BUS.get() else {
            return;
        };
        in_background(move || {
            let shown = lock(&bus.shown).remove(&alert_id);
            if let Some((id, _)) = shown {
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
            let replaces = shown.get(&alert.id).map_or(0, |(id, _)| *id);
            let app = crate::host::app_id();
            let mut hints = HashMap::from([
                ("desktop-entry", Value::from(app.as_str())),
                ("category", Value::from("im.received")),
                ("suppress-sound", Value::from(!alert.sound)),
            ]);
            if alert.sound {
                hints.insert("sound-name", Value::from("message-new-instant"));
            }
            let actions = ["default", "Open"];
            let body = escape(&alert.body);
            let args = (
                "TurboPaseo", replaces, app.as_str(), alert.title.as_str(), body.as_str(), &actions[..], hints, -1,
            );
            let reply = self.conn.call_method(Some(NAME), PATH, Some(NAME), "Notify", &args)?;
            let id: u32 = reply.body().deserialize()?;
            shown.insert(alert.id.clone(), (id, alert.target.clone()));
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
        // The window activation token arrives before its click.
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
                    let Some(target) = forget(id) else {
                        continue;
                    };
                    let token = token.take().filter(|(of, _)| *of == id).map(|(_, token)| token);
                    let _ = tx.send(DaemonEvent::AlertOpened { target, token });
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

    /// Drops a notification and returns what it opens, `None` if it is not one of ours.
    fn forget(id: u32) -> Option<AlertTarget> {
        let bus = BUS.get()?.as_ref()?;
        let mut shown = lock(&bus.shown);
        let alert_id = shown.iter().find(|(_, (of, _))| *of == id).map(|(alert, _)| alert.clone())?;
        shown.remove(&alert_id).map(|(_, target)| target)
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
