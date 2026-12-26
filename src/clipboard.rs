//! Clipboard I/O, sequence-number synchronization, and low-power background pasteboard watcher.
//!
//! Encapsulates `ClipboardBackend`, `SystemClipboard`, `ClipWatcher`, manual paste reads,
//! auto-watch polling, and outgoing writes behind `ClipboardMonitor`. All sequence-number
//! updates pass through one internal sync invariant so outgoing callouts never trigger
//! spurious self-reimports, and background wakes fire through a generic thread-safe callback
//! rather than coupling to `egui::Context`.

#[cfg(not(any(windows, target_os = "macos", test)))]
use std::sync::Arc;
#[cfg(any(windows, target_os = "macos", test))]
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

use crate::platform;

pub const CLIP_POLL_INTERVAL: Duration = Duration::from_millis(700);

pub type WakeCallback = Arc<dyn Fn() + Send + Sync>;

pub enum ClipboardRead {
    Text(String),
    Empty,
}

pub trait ClipboardBackend {
    fn sequence_number(&mut self) -> Option<u64>;
    fn get_text(&mut self) -> Result<ClipboardRead, String>;
    fn set_text(&mut self, text: &str) -> Result<(), String>;
}

pub struct SystemClipboard {
    inner: Option<arboard::Clipboard>,
}

impl SystemClipboard {
    pub fn new() -> Self {
        Self {
            inner: arboard::Clipboard::new().ok(),
        }
    }

    fn ensure(&mut self) -> Result<&mut arboard::Clipboard, String> {
        if self.inner.is_none() {
            self.inner = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?);
        }
        Ok(self.inner.as_mut().expect("clipboard initialized"))
    }
}

impl ClipboardBackend for SystemClipboard {
    fn sequence_number(&mut self) -> Option<u64> {
        platform::clipboard_sequence_number()
    }

    fn get_text(&mut self) -> Result<ClipboardRead, String> {
        match self.ensure()?.get_text() {
            Ok(text) => Ok(ClipboardRead::Text(text)),
            Err(arboard::Error::ContentNotAvailable) => Ok(ClipboardRead::Empty),
            Err(err) => Err(err.to_string()),
        }
    }

    fn set_text(&mut self, text: &str) -> Result<(), String> {
        self.ensure()?
            .set_text(text.to_string())
            .map_err(|e| e.to_string())
    }
}

#[cfg(any(windows, target_os = "macos", test))]
struct ClipWatcher {
    enabled: Arc<AtomicBool>,
    changed: Arc<AtomicBool>,
    seq_unavailable: Arc<AtomicBool>,
    last_seen_seq: Arc<AtomicU64>,
    stop: Arc<(Mutex<bool>, Condvar)>,
    handle: Option<std::thread::JoinHandle<()>>,
}

#[cfg(any(windows, target_os = "macos", test))]
impl ClipWatcher {
    #[cfg(any(windows, target_os = "macos"))]
    fn spawn(on_wake: WakeCallback, enabled: bool) -> Option<Self> {
        Self::spawn_with(
            on_wake,
            enabled,
            CLIP_POLL_INTERVAL,
            platform::clipboard_sequence_number,
        )
    }

    fn spawn_with<F>(
        on_wake: WakeCallback,
        enabled: bool,
        interval: Duration,
        mut seq_fn: F,
    ) -> Option<Self>
    where
        F: FnMut() -> Option<u64> + Send + 'static,
    {
        let initial_seq = seq_fn();
        let enabled_flag = Arc::new(AtomicBool::new(enabled));
        let changed_flag = Arc::new(AtomicBool::new(false));
        let seq_unavail = Arc::new(AtomicBool::new(initial_seq.is_none()));
        let last_seen = Arc::new(AtomicU64::new(initial_seq.unwrap_or(0)));
        let stop = Arc::new((Mutex::new(false), Condvar::new()));

        let t_enabled = Arc::clone(&enabled_flag);
        let t_changed = Arc::clone(&changed_flag);
        let t_unavail = Arc::clone(&seq_unavail);
        let t_last_seen = Arc::clone(&last_seen);
        let t_stop = Arc::clone(&stop);

        let handle = std::thread::Builder::new()
            .name("nbc-clip-watch".to_string())
            .spawn(move || {
                let (lock, cvar) = &*t_stop;
                let mut stopped = lock.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if *stopped {
                        break;
                    }
                    let (guard, _) = cvar
                        .wait_timeout(stopped, interval)
                        .unwrap_or_else(|e| e.into_inner());
                    stopped = guard;
                    if *stopped {
                        break;
                    }
                    drop(stopped);

                    if t_enabled.load(Ordering::Acquire) {
                        match seq_fn() {
                            Some(seq) => {
                                t_unavail.store(false, Ordering::Release);
                                let prev = t_last_seen.load(Ordering::Acquire);
                                if seq != prev {
                                    t_last_seen.store(seq, Ordering::Release);
                                    t_changed.store(true, Ordering::Release);
                                    on_wake();
                                }
                            }
                            None => {
                                if !t_unavail.swap(true, Ordering::AcqRel) {
                                    on_wake();
                                }
                            }
                        }
                    }

                    stopped = lock.lock().unwrap_or_else(|e| e.into_inner());
                }
            })
            .ok()?;

        Some(Self {
            enabled: enabled_flag,
            changed: changed_flag,
            seq_unavailable: seq_unavail,
            last_seen_seq: last_seen,
            stop,
            handle: Some(handle),
        })
    }

    fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Release);
    }

    fn is_seq_unavailable(&self) -> bool {
        self.seq_unavailable.load(Ordering::Acquire)
    }

    fn take_changed(&self) -> bool {
        self.changed.swap(false, Ordering::AcqRel)
    }

    fn sync_seq(&self, seq: u64) {
        self.last_seen_seq.store(seq, Ordering::Release);
    }
}

#[cfg(any(windows, target_os = "macos", test))]
impl Drop for ClipWatcher {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.stop;
        if let Ok(mut stopped) = lock.lock() {
            *stopped = true;
            cvar.notify_all();
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManualRead {
    NbcText(String),
    Empty,
    NotBridgeComp,
    Busy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchPoll {
    /// Fresh `NBC1|...` clipboard string ready to pass to `MatchSession::import_bridge_text`.
    pub candidate: Option<String>,
    /// Next timer repaint interval needed (retry backoff or non-watcher fallback); `None` when
    /// the background watcher is active and idle.
    pub repaint_after: Option<Duration>,
}

pub struct ClipboardMonitor {
    auto_watch: bool,
    watch_allowed: bool,
    last_clip_poll: Option<Instant>,
    last_clip_seq: Option<u64>,
    clip_retry_at: Option<Instant>,
    #[cfg(any(windows, target_os = "macos", test))]
    watcher: Option<ClipWatcher>,
    backend: Box<dyn ClipboardBackend>,
}

impl ClipboardMonitor {
    pub fn new(auto_watch: bool, watch_allowed: bool, on_wake: WakeCallback) -> Self {
        #[cfg(any(windows, target_os = "macos"))]
        let watcher = if watch_allowed {
            ClipWatcher::spawn(on_wake, auto_watch)
        } else {
            None
        };
        #[cfg(all(not(any(windows, target_os = "macos")), test))]
        let watcher = {
            let _ = on_wake;
            None
        };
        #[cfg(not(any(windows, target_os = "macos", test)))]
        let _ = on_wake;

        Self {
            auto_watch,
            watch_allowed,
            last_clip_poll: None,
            last_clip_seq: None,
            clip_retry_at: None,
            #[cfg(any(windows, target_os = "macos", test))]
            watcher,
            backend: Box::new(SystemClipboard::new()),
        }
    }

    #[cfg(test)]
    pub fn with_backend(
        auto_watch: bool,
        watch_allowed: bool,
        backend: Box<dyn ClipboardBackend>,
    ) -> Self {
        Self {
            auto_watch,
            watch_allowed,
            last_clip_poll: None,
            last_clip_seq: None,
            clip_retry_at: None,
            watcher: None,
            backend,
        }
    }

    #[cfg(test)]
    pub fn attach_test_watcher<F>(&mut self, on_wake: WakeCallback, interval: Duration, seq_fn: F)
    where
        F: FnMut() -> Option<u64> + Send + 'static,
    {
        self.watcher = ClipWatcher::spawn_with(
            on_wake,
            self.auto_watch && self.watch_allowed,
            interval,
            seq_fn,
        );
    }

    pub fn is_watch_enabled(&self) -> bool {
        self.auto_watch
    }

    pub fn set_watch_enabled(&mut self, enabled: bool) {
        self.auto_watch = enabled;
        if enabled {
            self.last_clip_poll = None;
        } else {
            self.clip_retry_at = None;
        }
        #[cfg(any(windows, target_os = "macos", test))]
        if let Some(w) = &self.watcher {
            w.set_enabled(enabled && self.watch_allowed);
        }
    }

    /// Single sequence-synchronization invariant for reads and outgoing writes.
    fn sync_seq(&mut self, seq: Option<u64>) {
        self.last_clip_seq = seq;
        #[cfg(any(windows, target_os = "macos", test))]
        if let (Some(w), Some(s)) = (&self.watcher, seq) {
            w.sync_seq(s);
        }
    }

    /// Writes an outgoing callout to the system clipboard and synchronizes the recorded sequence
    /// counter so auto-watch does not wake and re-read our own callout.
    pub fn write_text(&mut self, text: &str) -> Result<(), &'static str> {
        if self.backend.set_text(text).is_err() {
            return Err("Clipboard busy, try again");
        }
        let seq = self.backend.sequence_number();
        self.sync_seq(seq);
        Ok(())
    }

    /// Performs an explicit manual clipboard read (Paste comp button).
    pub fn read_manual(&mut self) -> ManualRead {
        let seq = self.backend.sequence_number();
        let text = match self.backend.get_text() {
            Ok(ClipboardRead::Text(t)) => {
                if let Some(cur_seq) = seq {
                    self.sync_seq(Some(cur_seq));
                }
                t
            }
            Ok(ClipboardRead::Empty) => {
                if let Some(cur_seq) = seq {
                    self.sync_seq(Some(cur_seq));
                }
                return ManualRead::Empty;
            }
            Err(_) => return ManualRead::Busy,
        };
        let trimmed = text.trim();
        if trimmed.starts_with("NBC1|") {
            ManualRead::NbcText(trimmed.to_string())
        } else {
            ManualRead::NotBridgeComp
        }
    }

    /// Polls auto-watch state using the background watcher when available or a 700ms timer
    /// fallback when OS sequence numbers are unavailable.
    pub fn poll_watch(&mut self, now: Instant, last_imported_nbc: Option<&str>) -> WatchPoll {
        if !self.auto_watch || !self.watch_allowed {
            #[cfg(any(windows, target_os = "macos", test))]
            if let Some(w) = &self.watcher {
                w.set_enabled(false);
            }
            self.clip_retry_at = None;
            return WatchPoll {
                candidate: None,
                repaint_after: None,
            };
        }

        #[cfg(any(windows, target_os = "macos", test))]
        let (watcher_active, woken_by_watcher) = if let Some(w) = &self.watcher {
            w.set_enabled(true);
            (!w.is_seq_unavailable(), w.take_changed())
        } else {
            (false, false)
        };
        #[cfg(not(any(windows, target_os = "macos", test)))]
        let (watcher_active, woken_by_watcher) = (false, false);

        let retry_due = self.clip_retry_at.is_some_and(|t| now >= t);
        let should_poll = if woken_by_watcher || retry_due {
            true
        } else if watcher_active {
            self.last_clip_poll.is_none()
        } else {
            self.last_clip_poll
                .is_none_or(|prev| now.saturating_duration_since(prev) >= CLIP_POLL_INTERVAL)
        };

        let mut candidate = None;
        if should_poll {
            self.last_clip_poll = Some(now);
            let seq = self.backend.sequence_number();
            if let Some(cur_seq) = seq
                && self.last_clip_seq == Some(cur_seq)
            {
                self.clip_retry_at = None;
            } else {
                match self.backend.get_text() {
                    Ok(ClipboardRead::Text(t)) => {
                        if let Some(cur_seq) = seq {
                            self.sync_seq(Some(cur_seq));
                        }
                        self.clip_retry_at = None;
                        let trimmed = t.trim();
                        if trimmed.starts_with("NBC1|")
                            && !(seq.is_none() && last_imported_nbc == Some(trimmed))
                        {
                            candidate = Some(trimmed.to_string());
                        }
                    }
                    Ok(ClipboardRead::Empty) => {
                        if let Some(cur_seq) = seq {
                            self.sync_seq(Some(cur_seq));
                        }
                        self.clip_retry_at = None;
                    }
                    Err(_) => {
                        self.clip_retry_at = Some(now + CLIP_POLL_INTERVAL);
                    }
                }
            }
        }

        let repaint_after = if let Some(retry_at) = self.clip_retry_at {
            Some(
                retry_at
                    .saturating_duration_since(now)
                    .max(Duration::from_millis(16)),
            )
        } else if !watcher_active {
            Some(CLIP_POLL_INTERVAL)
        } else {
            None
        };

        WatchPoll {
            candidate,
            repaint_after,
        }
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Default)]
    pub struct FakeClipState {
        pub seq: Option<u64>,
        pub text: Option<String>,
        pub fail_read: bool,
        pub fail_write: bool,
        pub read_calls: usize,
        pub written: Vec<String>,
    }

    pub struct FakeClipboard(pub Rc<RefCell<FakeClipState>>);

    impl ClipboardBackend for FakeClipboard {
        fn sequence_number(&mut self) -> Option<u64> {
            self.0.borrow().seq
        }

        fn get_text(&mut self) -> Result<ClipboardRead, String> {
            let mut st = self.0.borrow_mut();
            st.read_calls += 1;
            if st.fail_read {
                return Err("clipboard busy".to_string());
            }
            match &st.text {
                Some(t) => Ok(ClipboardRead::Text(t.clone())),
                None => Ok(ClipboardRead::Empty),
            }
        }

        fn set_text(&mut self, text: &str) -> Result<(), String> {
            let mut st = self.0.borrow_mut();
            if st.fail_write {
                return Err("clipboard busy".to_string());
            }
            st.text = Some(text.to_string());
            if let Some(s) = st.seq.as_mut() {
                *s += 1;
            }
            st.written.push(text.to_string());
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::{FakeClipState, FakeClipboard};
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::atomic::AtomicUsize;

    fn test_monitor(
        auto_watch: bool,
        watch_allowed: bool,
    ) -> (ClipboardMonitor, Rc<RefCell<FakeClipState>>) {
        let state = Rc::new(RefCell::new(FakeClipState {
            seq: Some(1),
            ..Default::default()
        }));
        let monitor = ClipboardMonitor::with_backend(
            auto_watch,
            watch_allowed,
            Box::new(FakeClipboard(Rc::clone(&state))),
        );
        (monitor, state)
    }

    #[test]
    fn sequence_gated_poll_skips_unchanged_and_reemits_same_text_on_new_sequence() {
        let (mut mon, clip) = test_monitor(true, true);
        let nbc = "NBC1|AB|H|105:Malfurion,64:Jaina|1|1".to_string();
        {
            let mut st = clip.borrow_mut();
            st.seq = Some(42);
            st.text = Some(nbc.clone());
        }

        let t0 = Instant::now();
        let poll1 = mon.poll_watch(t0, None);
        assert_eq!(clip.borrow().read_calls, 1);
        assert_eq!(poll1.candidate.as_deref(), Some(nbc.as_str()));

        // Polling again with the same sequence performs ZERO clipboard text reads.
        let poll2 = mon.poll_watch(t0 + Duration::from_secs(1), Some(&nbc));
        assert_eq!(clip.borrow().read_calls, 1);
        assert_eq!(poll2.candidate, None);

        // Re-copying the exact same NBC1 text bumps sequence and re-emits candidate.
        clip.borrow_mut().seq = Some(43);
        let poll3 = mon.poll_watch(t0 + Duration::from_secs(2), Some(&nbc));
        assert_eq!(clip.borrow().read_calls, 2);
        assert_eq!(poll3.candidate.as_deref(), Some(nbc.as_str()));
    }

    #[test]
    fn manual_read_reports_empty_invalid_and_busy_while_watch_stays_quiet() {
        let (mut mon, clip) = test_monitor(true, true);

        // Watch on non-NBC1 text emits no candidate.
        {
            let mut st = clip.borrow_mut();
            st.seq = Some(10);
            st.text = Some("not a blitz export".to_string());
        }
        let poll = mon.poll_watch(Instant::now(), None);
        assert_eq!(poll.candidate, None);

        // Manual read reports explicit outcomes.
        assert_eq!(mon.read_manual(), ManualRead::NotBridgeComp);

        clip.borrow_mut().text = None;
        assert_eq!(mon.read_manual(), ManualRead::Empty);

        clip.borrow_mut().fail_read = true;
        assert_eq!(mon.read_manual(), ManualRead::Busy);
    }

    #[test]
    fn write_text_syncs_sequence_counter_so_own_callout_never_triggers_re_read() {
        let (mut mon, clip) = test_monitor(true, true);
        let wakes = Arc::new(AtomicUsize::new(0));
        let wakes_t = Arc::clone(&wakes);
        let seq_src = Arc::new(AtomicU64::new(5));
        let seq_src_t = Arc::clone(&seq_src);
        mon.attach_test_watcher(
            Arc::new(move || {
                wakes_t.fetch_add(1, Ordering::AcqRel);
            }),
            Duration::from_millis(10),
            move || Some(seq_src_t.load(Ordering::Acquire)),
        );
        clip.borrow_mut().seq = Some(5);
        clip.borrow_mut().text = Some("old".to_string());

        let t0 = Instant::now();
        let _ = mon.poll_watch(t0, None);
        assert_eq!(clip.borrow().read_calls, 1);

        // Write an outgoing callout (FakeClipboard bumps seq 5 -> 6).
        assert!(mon.write_text("/bg OPENER").is_ok());
        seq_src.store(6, Ordering::Release);
        std::thread::sleep(Duration::from_millis(30));

        // Neither watcher nor poll_watch should re-read our own outgoing write.
        let poll = mon.poll_watch(t0 + Duration::from_secs(5), None);
        assert_eq!(clip.borrow().read_calls, 1);
        assert_eq!(poll.candidate, None);
        assert_eq!(
            poll.repaint_after, None,
            "active idle watcher must not schedule timed repaints"
        );
        assert_eq!(wakes.load(Ordering::Acquire), 0);
    }

    #[test]
    fn clip_watcher_wakes_on_change_bypasses_due_retries_on_busy_and_falls_back_on_none() {
        let (mut mon, clip) = test_monitor(true, true);
        let wakes = Arc::new(AtomicUsize::new(0));
        let wakes_t = Arc::clone(&wakes);
        let seq_src = Arc::new(AtomicU64::new(10));
        let seq_src_t = Arc::clone(&seq_src);
        mon.attach_test_watcher(
            Arc::new(move || {
                wakes_t.fetch_add(1, Ordering::AcqRel);
            }),
            Duration::from_millis(10),
            move || {
                let v = seq_src_t.load(Ordering::Acquire);
                (v != 0).then_some(v)
            },
        );

        {
            let mut st = clip.borrow_mut();
            st.seq = Some(10);
            st.text = Some("ordinary text".to_string());
        }

        // Initial poll reads once, syncs sequence, and schedules ZERO idle repaints.
        let t0 = Instant::now();
        let p0 = mon.poll_watch(t0, None);
        assert_eq!(clip.borrow().read_calls, 1);
        assert_eq!(p0.repaint_after, None);

        // While idle with unchanged sequence, even after 10s, ZERO reads and ZERO timed repaints.
        let p_idle = mon.poll_watch(t0 + Duration::from_secs(10), None);
        assert_eq!(clip.borrow().read_calls, 1);
        assert_eq!(p_idle.repaint_after, None);

        // Sequence changes -> watcher invokes wake callback and signals changed -> immediate poll!
        {
            let mut st = clip.borrow_mut();
            st.seq = Some(11);
            st.text = Some("NBC1|AB|H|105:Malfurion,64:Jaina|1|0".to_string());
        }
        seq_src.store(11, Ordering::Release);
        let wait_deadline = Instant::now() + Duration::from_secs(1);
        while wakes.load(Ordering::Acquire) == 0 && Instant::now() < wait_deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            wakes.load(Ordering::Acquire) >= 1,
            "watcher must invoke wake callback"
        );

        let t_wake = t0 + Duration::from_millis(5);
        mon.last_clip_poll = Some(t0);
        let p_wake = mon.poll_watch(t_wake, None);
        assert_eq!(clip.borrow().read_calls, 2);
        assert_eq!(
            p_wake.candidate.as_deref(),
            Some("NBC1|AB|H|105:Malfurion,64:Jaina|1|0")
        );
        assert_eq!(p_wake.repaint_after, None);

        // Busy clipboard on wake -> schedules 700ms retry, then succeeds once free.
        {
            let mut st = clip.borrow_mut();
            st.seq = Some(12);
            st.text = Some("NBC1|WSG|A|105:Malfurion,64:Jaina,261:Valeera|0|0".to_string());
            st.fail_read = true;
        }
        let wakes_before = wakes.load(Ordering::Acquire);
        seq_src.store(12, Ordering::Release);
        let wait_deadline = Instant::now() + Duration::from_secs(1);
        while wakes.load(Ordering::Acquire) == wakes_before && Instant::now() < wait_deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        let t_busy = t_wake + Duration::from_millis(20);
        let p_busy = mon.poll_watch(t_busy, None);
        assert_eq!(clip.borrow().read_calls, 3);
        assert_eq!(p_busy.candidate, None);
        assert_eq!(p_busy.repaint_after, Some(CLIP_POLL_INTERVAL));

        // Before 700ms retry expires -> no premature retry.
        clip.borrow_mut().fail_read = false;
        let p_early = mon.poll_watch(t_busy + Duration::from_millis(300), None);
        assert_eq!(clip.borrow().read_calls, 3);
        assert!(p_early.repaint_after.is_some());

        // At 700ms retry -> succeeds and returns to zero-repaint idle state.
        let p_retry = mon.poll_watch(t_busy + CLIP_POLL_INTERVAL, None);
        assert_eq!(clip.borrow().read_calls, 4);
        assert_eq!(
            p_retry.candidate.as_deref(),
            Some("NBC1|WSG|A|105:Malfurion,64:Jaina,261:Valeera|0|0")
        );
        assert_eq!(p_retry.repaint_after, None);

        // Sequence becomes unavailable (`None`) -> watcher flags seq_unavailable and timer fallback resumes.
        seq_src.store(0, Ordering::Release);
        let wait_deadline = Instant::now() + Duration::from_secs(1);
        while !mon.watcher.as_ref().unwrap().is_seq_unavailable() && Instant::now() < wait_deadline
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(mon.watcher.as_ref().unwrap().is_seq_unavailable());
        {
            let mut st = clip.borrow_mut();
            st.seq = None;
            st.text = Some("NBC1|BFG|H|105:Malfurion|0|0".to_string());
        }
        let t_fallback = t_busy + CLIP_POLL_INTERVAL * 2;
        let p_fallback = mon.poll_watch(t_fallback, None);
        assert_eq!(
            p_fallback.candidate.as_deref(),
            Some("NBC1|BFG|H|105:Malfurion|0|0")
        );
        assert_eq!(
            p_fallback.repaint_after,
            Some(CLIP_POLL_INTERVAL),
            "unavailable sequence must fall back to 700ms timer polling"
        );
    }

    #[test]
    fn toggle_watch_off_clears_retry_and_disables_polling() {
        let (mut mon, clip) = test_monitor(true, true);
        clip.borrow_mut().fail_read = true;
        let t0 = Instant::now();
        let p = mon.poll_watch(t0, None);
        assert!(p.repaint_after.is_some());

        mon.set_watch_enabled(false);
        assert!(!mon.is_watch_enabled());
        let p_off = mon.poll_watch(t0 + CLIP_POLL_INTERVAL, None);
        assert_eq!(p_off.candidate, None);
        assert_eq!(p_off.repaint_after, None);
    }
}
