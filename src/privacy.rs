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
    pub captured: Arc<Mutex<Option<CapturedPrimary>>>,
    pub shielded: Arc<Mutex<Option<ShieldedPrimary>>>,
    detached: Mutex<Option<DetachedPrimary>>,
    #[cfg(target_os = "macos")]
    input: Mutex<Option<local_input::Filter>>,
    awake: Mutex<Option<std::process::Child>>,
    pub prevent_sleep: bool,
    changed: Mutex<Option<Instant>>,
}

impl Privacy {
    pub fn new(
        detach: bool,
        capture: bool,
        captured: Arc<Mutex<Option<CapturedPrimary>>>,
        shielded: Arc<Mutex<Option<ShieldedPrimary>>>,
        prevent_sleep: bool,
    ) -> Self {
        Self {
            detach,
            capture,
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
            crate::shield::show(&[id])?;
        }
        if self.detach {
            let guard = crate::install_overlay("detach", DetachedPrimary::install, id).await?;
            *self.detached.lock().unwrap() = Some(guard);
            *self.changed.lock().unwrap() = Some(Instant::now());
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

    pub fn reconcile(&self) -> Result<bool> {
        #[cfg(target_os = "macos")]
        {
            ensure!(
                self.input
                    .lock()
                    .unwrap()
                    .as_ref()
                    .is_some_and(local_input::Filter::active),
                "local input filter stopped"
            );
            if let Some(guard) = self.detached.lock().unwrap().as_mut() {
                if guard.reconcile()? {
                    *self.changed.lock().unwrap() = Some(Instant::now());
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub fn finish(&self, release: impl FnOnce()) {
        // CGDisplayCapture prevents loginwindow from locking. The helper
        // already covers the physical panels underneath the capture.
        drop(self.captured.lock().unwrap().take());
        #[cfg(target_os = "macos")]
        wait_for_lock();
        // SkyLight rejects a quick disable -> enable (CGError 1001).
        // Lock *before* this dwell, including after a late hotplug.
        if let Some(t) = self.changed.lock().unwrap().take() {
            std::thread::sleep(Duration::from_secs(3).saturating_sub(t.elapsed()));
        }
        if let Some(mut child) = self.awake.lock().unwrap().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        #[cfg(target_os = "macos")]
        wait_for_lock();
        drop(self.detached.lock().unwrap().take());
        drop(self.shielded.lock().unwrap().take());
        release();
        #[cfg(target_os = "macos")]
        {
            let _ = crate::shield::hide();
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
    fn lock_requires_consecutive_positive_readings() {
        let mut states = [Some(true), None, Some(false), Some(true), Some(true)].into_iter();
        let mut polls = 0;
        assert!(confirm_lock(|| states.next().unwrap(), || polls += 1));
        assert_eq!(polls, 4);
        assert!(!confirm_lock(|| None, || {}));
        assert!(!confirm_lock(|| Some(false), || {}));
    }
}
