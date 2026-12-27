//! Session and sleep signals from logind on the system bus (M12a-2, ADR-0034): `PrepareForSleep` on the manager and
//! `Lock` / `Unlock` on our own session. They become the same desktop events that Windows session notifications
//! give, so the island and the dock slow their polls while nobody can use them and refresh once afterwards.
//! Without a system bus or without logind (a container, a minimal desktop) nothing is started and the polls run
//! at their normal pace. Nothing from the bus is logged.

use std::env;
use std::thread;

use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::message::Type;
use zbus::zvariant::OwnedObjectPath;
use zbus::MatchRule;

use super::controller::DesktopEvent;
use super::session::{pump, SessionSignal, SignalSource};

const LOGIND: &str = "org.freedesktop.login1";
const MANAGER_PATH: &str = "/org/freedesktop/login1";
const MANAGER_INTERFACE: &str = "org.freedesktop.login1.Manager";

struct BusSource {
    messages: MessageIterator,
    /// The object path of our own session, when logind could tell it; other sessions' locks are not ours.
    session_path: Option<String>,
}

impl SignalSource for BusSource {
    fn next_signal(&mut self) -> Option<SessionSignal> {
        loop {
            let message = self.messages.next()?.ok()?;
            let header = message.header();
            let member = header.member().map(|m| m.as_str().to_owned());
            let path = header.path().map(|p| p.as_str().to_owned());
            match member.as_deref() {
                Some("PrepareForSleep") => {
                    if let Ok(starting) = message.body().deserialize::<bool>() {
                        return Some(SessionSignal::PrepareForSleep(starting));
                    }
                }
                Some(name @ ("Lock" | "Unlock")) if self.is_ours(path.as_deref()) => {
                    return Some(if name == "Lock" {
                        SessionSignal::Lock
                    } else {
                        SessionSignal::Unlock
                    });
                }
                _ => {}
            }
        }
    }
}

impl BusSource {
    fn is_ours(&self, path: Option<&str>) -> bool {
        match (&self.session_path, path) {
            (Some(ours), Some(path)) => ours == path,
            (None, _) => true,
            (Some(_), None) => false,
        }
    }
}

fn own_session_path(connection: &Connection) -> Option<String> {
    let id = env::var("XDG_SESSION_ID").ok()?;
    let manager = Proxy::new(connection, LOGIND, MANAGER_PATH, MANAGER_INTERFACE).ok()?;
    let path: OwnedObjectPath = manager.call("GetSession", &(id.as_str(),)).ok()?;
    Some(path.as_str().to_owned())
}

fn open() -> Option<BusSource> {
    let connection = Connection::system().ok()?;
    let session_path = own_session_path(&connection);
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(LOGIND)
        .ok()?
        .build();
    let messages = MessageIterator::for_match_rule(rule, &connection, None).ok()?;
    Some(BusSource {
        messages,
        session_path,
    })
}

/// Starts listening on a background thread that lives as long as the process. Returns false when there is
/// no system bus to listen on.
pub fn spawn(emit: impl Fn(DesktopEvent) + Send + 'static) -> bool {
    let Some(mut source) = open() else {
        return false;
    };
    thread::Builder::new()
        .name("logind-signals".to_owned())
        .spawn(move || pump(&mut source, emit))
        .is_ok()
}

#[cfg(test)]
mod tests {
    use std::process::Command;
    use std::sync::mpsc;
    use std::time::Duration;

    use super::spawn;
    use crate::shell::controller::DesktopEvent;

    /// The first session of the current user, as logind numbers it.
    fn own_session() -> Option<String> {
        let uid = Command::new("id").arg("-u").output().ok()?;
        let uid = String::from_utf8(uid.stdout).ok()?;
        let shown = Command::new("loginctl")
            .args(["show-user", uid.trim(), "-p", "Sessions", "--value"])
            .output()
            .ok()?;
        let shown = String::from_utf8(shown.stdout).ok()?;
        shown.split_whitespace().next().map(str::to_owned)
    }

    fn loginctl(verb: &str, session: &str) -> bool {
        Command::new("loginctl")
            .args([verb, session])
            .status()
            .is_ok_and(|status| status.success())
    }

    /// Real logind, real signals: needs systemd as the init system and a session of the current user.
    #[test]
    #[ignore = "needs systemd and logind on the system bus: scripts/linux-x11-suite.sh"]
    fn lock_and_unlock_of_the_own_session_arrive_as_desktop_events() {
        let (sender, receiver) = mpsc::channel();
        assert!(spawn(move |event| {
            let _ = sender.send(event);
        }));
        let session = own_session().expect("a session of the current user");
        std::thread::sleep(Duration::from_millis(500));

        assert!(loginctl("lock-session", &session));
        let locked = receiver.recv_timeout(Duration::from_secs(5));
        assert!(
            matches!(locked, Ok(DesktopEvent::SessionLocked)),
            "{locked:?}"
        );
        assert!(loginctl("unlock-session", &session));
        let unlocked = receiver.recv_timeout(Duration::from_secs(5));
        assert!(
            matches!(unlocked, Ok(DesktopEvent::SessionUnlocked)),
            "{unlocked:?}"
        );
    }
}
