//! Wakes the displays when a client authenticates, ahead of its capture.
//!
//! With the Mac locked and its displays asleep, ScreenCaptureKit lists no
//! displays at all and display reconfigurations fail with CGError 1014, so a
//! session can't start. Waking them when the client authenticates gives them
//! time to come up before the capture starts; the capture start also wakes
//! and waits (`virtual_display::wake_displays_and_wait`). Waking is what a
//! local keypress does: it never unlocks the Mac.
//!
//! By default macrdp runs caffeinate for its whole life. The optional
//! SessionAwake hook scopes that to the served connection instead. With
//! --allow-sleep neither path holds a power assertion.

use ironrdp_server::ConnectionHandler;

/// Wakes the displays when a client authenticates.
pub struct AwakeHook;

impl ConnectionHandler for AwakeHook {
    fn on_authenticated(&mut self, success: bool, _reason: Option<&str>) {
        if success && crate::virtual_display::any_display_asleep() {
            tracing::info!("a client authenticated while the displays sleep; waking them");
            crate::virtual_display::wake_display();
        }
    }
}

#[cfg(target_os = "macos")]
pub use session::SessionAwake;

#[cfg(target_os = "macos")]
mod session {
    use ironrdp_server::{ConnectionHandler, ConnectionInfo, PostConnectionAction, ServerError};
    use std::net::SocketAddr;
    use std::process::{Child, Command};
    use std::time::Duration;

    /// macrdp serves one console at a time. A preempting connection can
    /// authenticate before the old one ends, so acquire on activation, never
    /// on a TCP accept or an authentication callback.
    #[derive(Default)]
    pub struct SessionAwake(Option<Child>);

    impl SessionAwake {
        fn release(&mut self) {
            if let Some(mut child) = self.0.take() {
                // Reap even if caffeinate already exited. -w ties its lifetime
                // to this process if shutdown bypasses Drop.
                let _ = child.kill();
                if let Err(e) = child.wait() {
                    tracing::warn!(%e, "could not reap session caffeinate");
                }
                tracing::info!("released session sleep assertions");
            }
        }
    }

    impl ConnectionHandler for SessionAwake {
        fn on_connection_info(&mut self, _info: &ConnectionInfo) {
            if self.0.is_some() {
                return;
            }
            match Command::new("/usr/bin/caffeinate")
                .args(["-di", "-w", &std::process::id().to_string()])
                .spawn()
            {
                Ok(child) => {
                    tracing::info!(
                        caffeinate_pid = child.id(),
                        "preventing idle sleep for this session"
                    );
                    self.0 = Some(child);
                }
                Err(e) => tracing::warn!(%e, "could not prevent idle sleep during the session"),
            }
        }

        fn on_disconnected(
            &mut self,
            _: SocketAddr,
            _: Duration,
            _: Option<&ServerError>,
        ) -> PostConnectionAction {
            self.release();
            PostConnectionAction::Continue
        }
    }

    impl Drop for SessionAwake {
        fn drop(&mut self) {
            self.release();
        }
    }

    #[test]
    fn login_agent_holds_one_assertion_process_per_served_connection() {
        let mut hook = SessionAwake::default();
        let peer = "127.0.0.1:12345".parse().unwrap();
        let info = ConnectionInfo::new(
            0,
            ironrdp_pdu::gcc::KeyboardType::IBM_ENHANCED,
            String::new(),
        );
        hook.on_authenticated(false, None);
        hook.on_authenticated(true, None);
        assert!(hook.0.is_none());
        hook.on_connection_info(&info);
        let pid = hook.0.as_ref().unwrap().id();
        hook.on_connection_info(&info);
        assert_eq!(hook.0.as_ref().unwrap().id(), pid);
        hook.on_disconnected(peer, Duration::ZERO, None);
        assert!(hook.0.is_none());
        hook.on_disconnected(peer, Duration::ZERO, None);
        hook.on_connection_info(&info);
        assert!(hook.0.is_some());
    }
}
