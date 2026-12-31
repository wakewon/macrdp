//! Detects an audio capture stream that has gone stale: ScreenCaptureKit keeps
//! delivering buffers, but every sample is zero while the Mac is in fact playing
//! sound.
//!
//! Seen live: a stream bound while the virtual display is being re-moded or
//! arranged can deliver only zeros for the rest of the session (2026-11-30, and
//! again 2026-12-08 on the first connection after a restart, when the one rebind
//! `capture.rs` asks for came 0.8 s after the re-mode and macOS was still
//! settling the displays). macrdp drops all-zero audio (`SilenceGate`), so the
//! client got no sound at all.
//!
//! CoreAudio can report active output I/O even during digital silence. Only
//! probe a stream until it delivers its first nonzero sample. Require active
//! output observations spanning [`ZERO_WINDOW`] while it delivers zeros, and
//! bound retries in case the device stays busy without producing sound.

use std::time::{Duration, Instant};

/// How long output I/O must stay active while a new stream delivers only zeros.
pub const ZERO_WINDOW: Duration = Duration::from_millis(1500);

/// CoreAudio is asked at most this often while zeros keep coming.
const QUERY_EVERY: Duration = Duration::from_millis(500);

/// Rebuilds per connection, at most, until audible audio arrives again.
pub const MAX_REBUILDS: u32 = 5;

/// Wait after a rebuild before the next one may happen; doubles each time.
const BACKOFF_BASE: Duration = Duration::from_secs(2);
const BACKOFF_MAX: Duration = Duration::from_secs(30);

/// Per-connection state of the detector.
#[derive(Debug, Default)]
pub struct StaleSilence {
    received_nonzero: bool,
    active_since: Option<Instant>,
    last_query: Option<Instant>,
    rebuilds: u32,
    next_allowed: Option<Instant>,
}

impl StaleSilence {
    /// Each new SCStream must prove its own binding works. Keep the retry
    /// budget and backoff across restarts until we actually get audio.
    pub fn stream_started(&mut self) {
        self.received_nonzero = false;
        self.active_since = None;
    }

    /// Rebuilds done since audible audio last arrived.
    pub fn rebuilds(&self) -> u32 {
        self.rebuilds
    }

    /// Feeds one captured buffer. `all_zero`: every sample in it is zero.
    /// `output_active` checks the default device's I/O state when needed.
    /// Returns true when the stream should be rebuilt now.
    pub fn observe(
        &mut self,
        now: Instant,
        all_zero: bool,
        output_active: impl FnOnce() -> Option<bool>,
    ) -> bool {
        if self.received_nonzero {
            return false;
        }
        if !all_zero {
            self.received_nonzero = true;
            self.active_since = None;
            self.rebuilds = 0;
            self.next_allowed = None;
            return false;
        }
        if self.rebuilds >= MAX_REBUILDS {
            return false;
        }
        if let Some(last) = self.last_query {
            let gap = now.duration_since(last);
            if gap < QUERY_EVERY {
                return false;
            }
            // A missed poll breaks the run of positive observations.
            if gap >= QUERY_EVERY * 2 {
                self.active_since = None;
            }
        }
        self.last_query = Some(now);
        if output_active() != Some(true) {
            self.active_since = None;
            return false;
        }
        let since = *self.active_since.get_or_insert(now);
        if now.duration_since(since) < ZERO_WINDOW || self.next_allowed.is_some_and(|t| now < t) {
            return false;
        }
        self.rebuilds += 1;
        self.next_allowed = Some(now + backoff(self.rebuilds));
        self.active_since = None;
        true
    }
}

fn backoff(rebuilds: u32) -> Duration {
    let factor = 1u32 << rebuilds.saturating_sub(1).min(4);
    (BACKOFF_BASE * factor).min(BACKOFF_MAX)
}

/// Whether the default output device has active I/O, including digital silence
/// (CoreAudio's `kAudioDevicePropertyDeviceIsRunningSomewhere`). `None` when
/// CoreAudio can't say.
#[cfg(target_os = "macos")]
pub fn output_playing() -> Option<bool> {
    use std::ffi::c_void;

    #[repr(C)]
    struct AudioObjectPropertyAddress {
        selector: u32,
        scope: u32,
        element: u32,
    }

    #[link(name = "CoreAudio", kind = "framework")]
    unsafe extern "C" {
        fn AudioObjectGetPropertyData(
            object_id: u32,
            address: *const AudioObjectPropertyAddress,
            qualifier_size: u32,
            qualifier: *const c_void,
            data_size: *mut u32,
            data: *mut c_void,
        ) -> i32;
    }

    const fn fourcc(s: &[u8; 4]) -> u32 {
        u32::from_be_bytes(*s)
    }
    const SYSTEM_OBJECT: u32 = 1; // kAudioObjectSystemObject
    const SCOPE_GLOBAL: u32 = fourcc(b"glob");
    const ELEMENT_MAIN: u32 = 0;

    fn get_u32(object: u32, selector: u32) -> Option<u32> {
        let address = AudioObjectPropertyAddress {
            selector,
            scope: SCOPE_GLOBAL,
            element: ELEMENT_MAIN,
        };
        let mut value: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        // SAFETY: `address` and `value` are live for the call, and `size` is
        // the size of `value`; CoreAudio writes at most `size` bytes.
        let status = unsafe {
            AudioObjectGetPropertyData(
                object,
                &address,
                0,
                std::ptr::null(),
                &mut size,
                (&mut value as *mut u32).cast(),
            )
        };
        (status == 0 && size as usize == std::mem::size_of::<u32>()).then_some(value)
    }

    let device = get_u32(SYSTEM_OBJECT, fourcc(b"dOut"))?; // kAudioHardwarePropertyDefaultOutputDevice
    if device == 0 {
        return None;
    }
    get_u32(device, fourcc(b"gone")).map(|running| running != 0) // kAudioDevicePropertyDeviceIsRunningSomewhere
}

#[cfg(not(target_os = "macos"))]
pub fn output_playing() -> Option<bool> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// Feeds zero buffers every 20 ms from `start` for `span`, returning the
    /// offsets (ms) at which a rebuild was asked for.
    fn feed_zeros(
        d: &mut StaleSilence,
        start: Instant,
        span: u64,
        playing: Option<bool>,
    ) -> Vec<u64> {
        let mut out = vec![];
        let mut t = 0;
        while t <= span {
            if d.observe(start + ms(t), true, || playing) {
                out.push(t);
                d.stream_started();
            }
            t += 20;
        }
        out
    }

    #[test]
    fn zeros_while_playing_rebuild_after_the_window() {
        let mut d = StaleSilence::default();
        let t0 = Instant::now();
        let hits = feed_zeros(&mut d, t0, 1600, Some(true));
        assert_eq!(hits, vec![1500]);
        assert_eq!(d.rebuilds(), 1);
    }

    #[test]
    fn zeros_while_nothing_plays_never_rebuild() {
        let mut d = StaleSilence::default();
        let t0 = Instant::now();
        assert!(feed_zeros(&mut d, t0, 60_000, Some(false)).is_empty());
        assert!(feed_zeros(&mut d, t0 + ms(60_020), 60_000, None).is_empty());
    }

    #[test]
    fn output_starting_after_long_idle_needs_a_full_active_window() {
        let mut d = StaleSilence::default();
        let t0 = Instant::now();
        assert!(feed_zeros(&mut d, t0, 59_980, Some(false)).is_empty());
        assert_eq!(
            feed_zeros(&mut d, t0 + ms(60_000), 1600, Some(true)),
            vec![1500]
        );
    }

    #[test]
    fn idle_or_unknown_output_breaks_the_active_window() {
        let t0 = Instant::now();
        for poll in [Some(false), None] {
            let mut d = StaleSilence::default();
            assert!(feed_zeros(&mut d, t0, 1000, Some(true)).is_empty());
            assert!(!d.observe(t0 + ms(1500), true, || poll));
            assert_eq!(
                feed_zeros(&mut d, t0 + ms(2000), 1600, Some(true)),
                vec![1500]
            );
        }
    }

    #[test]
    fn a_missed_poll_breaks_the_active_window() {
        let mut d = StaleSilence::default();
        let t0 = Instant::now();
        assert!(feed_zeros(&mut d, t0, 1000, Some(true)).is_empty());
        // No buffer arrived for the 1500 ms observation.
        assert_eq!(
            feed_zeros(&mut d, t0 + ms(2000), 1600, Some(true)),
            vec![1500]
        );
    }

    #[test]
    fn a_healthy_stream_can_go_quiet_while_the_device_stays_busy() {
        let mut d = StaleSilence::default();
        let t0 = Instant::now();
        assert!(feed_zeros(&mut d, t0, 1380, Some(true)).is_empty());
        assert!(!d.observe(t0 + ms(1400), false, || Some(true)));
        assert!(feed_zeros(&mut d, t0 + ms(1420), 600_000, Some(true)).is_empty());
        assert_eq!(d.rebuilds(), 0);
    }

    #[test]
    fn a_new_stream_does_not_inherit_the_previous_active_window() {
        let mut d = StaleSilence::default();
        let t0 = Instant::now();
        assert!(feed_zeros(&mut d, t0, 1480, Some(true)).is_empty());
        d.stream_started();
        assert_eq!(
            feed_zeros(&mut d, t0 + ms(1500), 1600, Some(true)),
            vec![1500]
        );
    }

    #[test]
    fn rebuilds_back_off_and_stop_at_the_cap() {
        let mut d = StaleSilence::default();
        let t0 = Instant::now();
        let hits = feed_zeros(&mut d, t0, 600_000, Some(true));
        assert_eq!(hits.len(), MAX_REBUILDS as usize);
        let gaps: Vec<u64> = hits.windows(2).map(|w| w[1] - w[0]).collect();
        // Each gap is at least the backoff for that rebuild (2, 4, 8, 16 s).
        for (i, gap) in gaps.iter().enumerate() {
            assert!(
                *gap >= backoff(i as u32 + 1).as_millis() as u64,
                "gap {i}: {gap}"
            );
        }
        assert!(gaps.windows(2).all(|w| w[1] > w[0]), "gaps grow: {gaps:?}");
    }

    #[test]
    fn audible_audio_restores_the_budget() {
        let mut d = StaleSilence::default();
        let t0 = Instant::now();
        feed_zeros(&mut d, t0, 600_000, Some(true));
        assert_eq!(d.rebuilds(), MAX_REBUILDS);
        let later = t0 + ms(700_000);
        assert!(!d.observe(later, false, || Some(true)));
        assert_eq!(d.rebuilds(), 0);
        d.stream_started();
        assert_eq!(feed_zeros(&mut d, later, 1600, Some(true)), vec![1500]);
    }

    /// Live check of the CoreAudio query; run by hand with
    /// `MACRDP_EXPECT_PLAYING=1|0 cargo test -- --ignored output_playing_answers_live`
    /// while something plays (or nothing does).
    #[test]
    #[ignore]
    #[cfg(target_os = "macos")]
    fn output_playing_answers_live() {
        let expected = std::env::var("MACRDP_EXPECT_PLAYING")
            .ok()
            .map(|v| v == "1");
        let got = output_playing();
        assert!(got.is_some(), "CoreAudio gave no answer");
        if let Some(e) = expected {
            assert_eq!(got, Some(e));
        }
    }

    #[test]
    fn coreaudio_is_asked_only_when_it_matters() {
        let mut d = StaleSilence::default();
        let t0 = Instant::now();
        let mut asked = 0;
        for t in (0..1500).step_by(20) {
            d.observe(t0 + ms(t), true, || {
                asked += 1;
                Some(false)
            });
        }
        assert_eq!(asked, 3, "poll output every 500 ms until the first signal");
        assert!(!d.observe(t0 + ms(1500), false, || unreachable!()));
        assert!(!d.observe(t0 + ms(5000), true, || unreachable!()));
    }
}
