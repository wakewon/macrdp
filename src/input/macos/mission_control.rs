//! Mission Control requests from a touch gesture or an optional RDP shortcut.
use super::ModifierState;
use crate::h264::{Gfx, OverviewHint};

pub(in crate::input) struct Shortcut {
    hint: Option<OverviewHint>,
    // Decide on the first down. A modifier can change before a repeat or release.
    consumed: Option<bool>,
}

impl Shortcut {
    pub(in crate::input) fn new(gfx: Option<&Gfx>) -> Self {
        Self {
            hint: gfx.map(Gfx::overview_hint),
            consumed: None,
        }
    }

    pub(super) fn reset(&mut self) {
        self.consumed = None;
    }

    pub(super) fn handle(
        &mut self,
        scan: u8,
        extended: bool,
        down: bool,
        mods: &ModifierState,
    ) -> bool {
        let hint = self.hint.as_ref();
        route(&mut self.consumed, scan, extended, down, mods, || {
            open("Ctrl+Up", hint)
        })
    }
}

fn route(
    consumed: &mut Option<bool>,
    scan: u8,
    extended: bool,
    down: bool,
    mods: &ModifierState,
    request: impl FnOnce(),
) -> bool {
    // Only E0 48 is the dedicated Up arrow. Leave keypad 8 alone even
    // when Num Lock is off and the two produce the same Mac keycode.
    if !extended || scan != 0x48 {
        return false;
    }
    if !down {
        return consumed.take().unwrap_or(false);
    }
    *consumed.get_or_insert_with(|| {
        let matched = mods.has_ctrl() && !mods.has_shift() && !mods.has_alt() && !mods.has_cmd();
        if matched {
            request();
        }
        matched
    })
}

/// Ask Launch Services to open the system app asynchronously. A synthetic
/// Control-Up can instead reach the focused app when the shortcut is changed.
pub(super) fn open(source: &'static str, overview: Option<&OverviewHint>) {
    use objc2_app_kit::{NSRunningApplication, NSWorkspace, NSWorkspaceOpenConfiguration};
    use objc2_foundation::{NSError, NSString, NSURL};

    if let Some(overview) = overview {
        overview.begin();
    }
    let path = NSString::from_str("/System/Applications/Mission Control.app");
    let done = block2::RcBlock::new(move |_: *mut NSRunningApplication, error: *mut NSError| {
        if error.is_null() {
            tracing::info!("{source} Mission Control launch accepted");
        } else {
            // SAFETY: AppKit supplies the error for the lifetime of this call.
            let code = unsafe { (*error).code() };
            tracing::warn!(code, "{source} Mission Control launch failed");
        }
    });
    // SAFETY: All arguments live through the asynchronous launch request.
    // AppKit copies the completion block, which holds no input or session data.
    unsafe {
        let config = NSWorkspaceOpenConfiguration::configuration();
        config.setAddsToRecentItems(false);
        config.setPromptsUserIfNeeded(false);
        NSWorkspace::sharedWorkspace().openApplicationAtURL_configuration_completionHandler(
            &NSURL::fileURLWithPath(&path),
            &config,
            Some(&done),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_only_control_and_the_dedicated_up_arrow() {
        for mask in 0..32 {
            let mods = ModifierState {
                l_ctrl: mask & 1 != 0,
                r_ctrl: mask & 2 != 0,
                l_shift: mask & 4 != 0,
                r_alt: mask & 8 != 0,
                l_cmd: mask & 16 != 0,
                ..Default::default()
            };
            for (scan, extended) in [(0x48, true), (0x48, false), (0x50, true)] {
                let expected = scan == 0x48 && extended && (1..=3).contains(&mask);
                let mut count = 0;
                let mut held = None;
                for down in [true, true, false] {
                    assert_eq!(
                        route(&mut held, scan, extended, down, &mods, || count += 1),
                        expected
                    );
                }
                assert_eq!(count, usize::from(expected));
                assert_eq!(held, None);
            }
        }
    }

    #[test]
    fn preserves_the_first_down_until_up_or_reset() {
        let ctrl = ModifierState {
            l_ctrl: true,
            ..Default::default()
        };
        let plain = ModifierState::default();
        let mut key = Shortcut::new(None);
        assert!(!key.handle(0x48, true, true, &plain));
        assert!(!route(
            &mut key.consumed,
            0x48,
            true,
            true,
            &ctrl,
            || panic!()
        ));
        assert!(!key.handle(0x48, true, false, &ctrl));
        assert!(route(&mut key.consumed, 0x48, true, true, &ctrl, || {}));
        assert!(!key.handle(0x48, false, false, &plain));
        assert!(key.handle(0x48, true, true, &plain));
        assert!(key.handle(0x48, true, false, &plain));
        assert!(route(&mut key.consumed, 0x48, true, true, &ctrl, || {}));
        key.reset();
        assert!(!key.handle(0x48, true, true, &plain));
    }
}
