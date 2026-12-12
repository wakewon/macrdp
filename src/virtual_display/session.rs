//! One set of virtual displays per live desktop. Capture borrows these during
//! setup. The disconnect watcher restores overlays before releasing the set.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{anyhow, Result};

use super::{PrimaryOverride, VirtualDisplay};
use crate::multi_monitor::{ActiveMonitors, ExtraDisplays};

/// The configured target lives longer than a connection. The input and
/// audio handlers follow it, including any id change after sleep.
#[derive(Clone, Debug, Default)]
pub struct DisplayTarget(Arc<AtomicU32>);

impl DisplayTarget {
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn id(&self) -> Option<u32> {
        let id = self.0.load(Ordering::Acquire);
        (id != 0).then(|| super::current_id(id))
    }

    fn publish(&self, id: u32) {
        self.0.store(id, Ordering::Release);
        #[cfg(target_os = "macos")]
        crate::switcher_hud::set_display_id(id);
    }
}

/// A fresh snapshot is needed on each connection. A dock, monitor or the
/// user's choice of main display may have changed while the server was idle.
pub struct AttachedDisplays {
    pub primary: Arc<Mutex<VirtualDisplay>>,
    pub extras: Option<Arc<Mutex<ExtraDisplays>>>,
    pub physical_main: u32,
    active_monitors: ActiveMonitors,
    target: DisplayTarget,
    promotion: Option<Arc<Mutex<Option<PrimaryOverride>>>>,
    // Drop after the handles, so WindowServer sees the physical screens alone.
    _layout: crate::main_display::OriginalLayout,
}

impl AttachedDisplays {
    #[allow(clippy::too_many_arguments)]
    pub fn attach(
        (width, height): (u16, u16),
        hidpi: bool,
        scale: u32,
        target: DisplayTarget,
        active_monitors: ActiveMonitors,
        promotion: Option<Arc<Mutex<Option<PrimaryOverride>>>>,
        multi_monitor: bool,
        main_while_connected: bool,
    ) -> Result<Self> {
        let layout = crate::main_display::OriginalLayout::snapshot();
        let physical_main = layout.main;
        crate::main_display::set_physical_main(physical_main);

        // New virtual displays created at the boosted QoS of Tokio's workers
        // have stayed invisible to SCK for a minute. Use a default-QoS thread,
        // and join it before returning so cancellation can't orphan a display.
        let vd = std::thread::Builder::new()
            .name("macrdp-display".into())
            .spawn(move || {
                #[cfg(target_os = "macos")]
                unsafe {
                    unsafe extern "C" {
                        fn pthread_set_qos_class_self_np(qos: u32, relative_priority: i32) -> i32;
                    }
                    pthread_set_qos_class_self_np(0x15, 0); // QOS_CLASS_DEFAULT
                }
                // 60 Hz describes the panel, independent of capture cadence.
                VirtualDisplay::new(u32::from(width), u32::from(height), 60, hidpi, scale)
            })?
            .join()
            .map_err(|_| anyhow!("virtual display creation thread panicked"))??;
        let id = vd.display_id();
        if let Some(slot) = &promotion {
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = PrimaryOverride::install(id)?;
        }
        tracing::info!(
            display_id = id,
            width,
            height,
            scale,
            "session virtual display attached"
        );
        Ok(Self {
            primary: Arc::new(Mutex::new(vd)),
            extras: multi_monitor.then(|| {
                Arc::new(Mutex::new(
                    ExtraDisplays::default().with_main_while_connected(main_while_connected),
                ))
            }),
            physical_main,
            active_monitors,
            target,
            promotion,
            _layout: layout,
        })
    }

    pub fn ready(&self) {
        self.target.publish(self.id());
    }

    pub fn id(&self) -> u32 {
        let id = self
            .primary
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .display_id();
        super::current_id(id)
    }
}

impl Drop for AttachedDisplays {
    fn drop(&mut self) {
        self.target.publish(0);
        *self
            .active_monitors
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        if let Some(slot) = &self.promotion {
            drop(slot.lock().unwrap_or_else(|e| e.into_inner()).take());
        }
        if let Some(extras) = &self.extras {
            extras
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .release_all();
        }
        tracing::info!(display_id = self.id(), "releasing session virtual display");
        super::ID_REMAP
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handlers_follow_each_session_and_do_not_target_a_display_while_idle() {
        let target = DisplayTarget::default();
        let input = target.clone();
        assert_eq!(input.id(), None);
        target.publish(130_101);
        assert_eq!(input.id(), Some(130_101));
        target.publish(0);
        assert_eq!(input.id(), None);
        target.publish(130_102);
        assert_eq!(input.id(), Some(130_102));
    }
}
