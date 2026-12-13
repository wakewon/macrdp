//! Headless sessions share the console. Keep the physical barriers until
//! loginwindow confirms the lock, including on failed setup and takeover.
use crate::virtual_display::{self as vd, CapturedPrimary, DetachedPrimary, ShieldedPrimary};
use anyhow::{ensure, Result};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Privacy {
    pub detach: bool,
    pub capture: bool,
    skip_disconnect_lock: bool,
    pub captured: Arc<Mutex<Option<CapturedPrimary>>>,
    pub shielded: Arc<Mutex<Option<ShieldedPrimary>>>,
    detached: Mutex<Option<DetachedPrimary>>,
    #[cfg(target_os = "macos")]
    input: Mutex<Option<local_input::Filter>>,
    #[cfg(target_os = "macos")]
    helper: Mutex<Option<crate::shield::Session>>,
    #[cfg(target_os = "macos")]
    excluded: Mutex<u32>,
    awake: Mutex<Option<std::process::Child>>,
    pub prevent_sleep: bool,
    changed: Mutex<Option<Instant>>,
}

impl Privacy {
    pub fn new(
        detach: bool,
        capture: bool,
        skip_disconnect_lock: bool,
        captured: Arc<Mutex<Option<CapturedPrimary>>>,
        shielded: Arc<Mutex<Option<ShieldedPrimary>>>,
        prevent_sleep: bool,
    ) -> Self {
        Self {
            detach,
            capture,
            skip_disconnect_lock,
            captured,
            shielded,
            prevent_sleep,
            ..Self::default()
        }
    }

    // Called with the display gate held. Store each guard immediately, so
    // cancelling setup between steps takes the same protected exit path.
    pub async fn engage(&self, id: u32) -> Result<()> {
        #[cfg(target_os = "macos")]
        {
            *self.input.lock().unwrap() = Some(local_input::Filter::start()?);
            if self.prevent_sleep {
                *self.awake.lock().unwrap() = crate::prevent_sleep("-d");
            }
            *self.helper.lock().unwrap() = Some(crate::shield::Session::start(id)?);
            *self.excluded.lock().unwrap() = id;
        }
        if self.detach {
            let guard = crate::install_overlay("detach", DetachedPrimary::install, id).await?;
            *self.detached.lock().unwrap() = Some(guard);
            self.settle().await?;
        } else if self.capture {
            let guard = crate::install_overlay("capture", CapturedPrimary::install, id).await?;
            *self.captured.lock().unwrap() = Some(guard);
            *self.changed.lock().unwrap() = Some(Instant::now());
        } else {
            let guard = crate::install_overlay("shield", ShieldedPrimary::install, id).await?;
            *self.shielded.lock().unwrap() = Some(guard);
        }
        Ok(())
    }

    pub async fn settle(&self) -> Result<()> {
        // WindowServer can report a successful transaction before the
        // panel actually disappears. Require two clean samples.
        let mut clean = false;
        for _ in 0..12 {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let stable = !self.reconcile()?;
            if stable && clean {
                return Ok(());
            }
            clean = stable;
        }
        anyhow::bail!("physical displays did not stay detached");
    }

    pub fn reconcile(&self) -> Result<bool> {
        #[cfg(target_os = "macos")]
        {
            ensure!(
                crate::shield::connected(),
                "physical shield helper disconnected"
            );
            ensure!(
                self.input
                    .lock()
                    .unwrap()
                    .as_ref()
                    .is_some_and(local_input::Filter::active),
                "local input filter stopped"
            );
            // A wake can change the virtual display number. Leaving the
            // old exclusion in place could black out the new desktop and
            // expose a physical panel that inherited the previous number.
            let mut excluded = self.excluded.lock().unwrap();
            let live = vd::current_id(*excluded);
            if live != *excluded {
                crate::shield::show(&[live])?;
                *excluded = live;
            }
            if let Some(guard) = self.detached.lock().unwrap().as_mut() {
                if guard.reconcile()? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn requires_lock(&self, normal_disconnect: bool) -> bool {
        !(self.detach && self.skip_disconnect_lock && normal_disconnect)
    }

    pub fn finish(&self, normal_disconnect: bool, release: impl FnOnce()) {
        // CGDisplayCapture prevents loginwindow from locking. The helper
        // already covers the physical panels underneath the capture.
        drop(self.captured.lock().unwrap().take());
        let lock = || {
            if self.requires_lock(normal_disconnect) {
                wait_for_lock();
            }
        };
        lock();
        // Preserve the capture-mode dwell. Detach no longer needs it.
        if let Some(t) = self.changed.lock().unwrap().take() {
            std::thread::sleep(Duration::from_secs(3).saturating_sub(t.elapsed()));
        }
        let physical = (
            self.detached.lock().unwrap().take(),
            self.shielded.lock().unwrap().take(),
        );
        release_locked(physical, lock, release);
        // Keep the display assertion through physical recovery. Sleeping
        // between enable and layout restoration caused CGError 1014.
        if let Some(mut child) = self.awake.lock().unwrap().take() {
            let _ = child.kill();
            let _ = child.wait();
        }

        #[cfg(target_os = "macos")]
        {
            // A fresh helper is installed on every new desktop. Shutdown
            // even if AppKit never acknowledged the last layout change.
            drop(self.helper.lock().unwrap().take());
            drop(self.input.lock().unwrap().take());
        }
    }
}

#[cfg(target_os = "macos")]
pub fn lock() -> bool {
    if vd::screen_is_locked() != Some(true) && !vd::request_lock() {
        let _ = std::process::Command::new("/usr/bin/open")
            .arg("/System/Library/CoreServices/ScreenSaverEngine.app")
            .status();
    }
    confirm_lock(vd::screen_is_locked, || {
        std::thread::sleep(Duration::from_millis(100))
    })
}

fn confirm_lock(mut read: impl FnMut() -> Option<bool>, mut poll: impl FnMut()) -> bool {
    let mut confirmed = false;
    for _ in 0..30 {
        let locked = read() == Some(true);
        if locked && confirmed {
            return true;
        }
        confirmed = locked;
        poll();
    }
    false
}

// Keep both guards alive through the final lock check. Restoring the
// layout requires the virtual display, so it must outlive the guards.
fn release_locked<T>(physical: T, lock: impl FnOnce(), release: impl FnOnce()) {
    lock();
    drop(physical);
    release();
}

#[cfg(not(target_os = "macos"))]
fn wait_for_lock() {}

#[cfg(target_os = "macos")]
fn wait_for_lock() {
    while !lock() {
        tracing::error!("lock not confirmed; keeping physical displays protected and retrying");
        std::thread::sleep(Duration::from_secs(2));
    }
}

#[cfg(target_os = "macos")]
mod local_input;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_normal_detach_can_opt_out_of_lock() {
        let mut policy = Privacy {
            detach: true,
            ..Privacy::default()
        };
        assert!(policy.requires_lock(true));
        policy.skip_disconnect_lock = true;
        assert!(!policy.requires_lock(true));
        assert!(policy.requires_lock(false));
        policy.detach = false;
        assert!(policy.requires_lock(true));
    }
    #[test]
    fn installed_guard_survives_until_lock_and_drops_before_virtual_display() {
        use std::cell::RefCell;
        struct Guard<'a>(&'a RefCell<Vec<&'static str>>);
        impl Drop for Guard<'_> {
            fn drop(&mut self) {
                self.0.borrow_mut().push("physical");
            }
        }
        let events = RefCell::new(Vec::new());
        release_locked(
            Some(Guard(&events)),
            || events.borrow_mut().push("locked"),
            || events.borrow_mut().push("virtual"),
        );
        assert_eq!(*events.borrow(), ["locked", "physical", "virtual"]);
    }

    #[test]
    fn lock_requires_consecutive_positive_readings() {
        let mut states = [Some(true), None, Some(false), Some(true), Some(true)].into_iter();
        let mut polls = 0;
        assert!(confirm_lock(|| states.next().unwrap(), || polls += 1));
        assert_eq!(polls, 4);
        assert!(!confirm_lock(|| None, || {}));
        assert!(!confirm_lock(|| Some(false), || {}));
    }
}
