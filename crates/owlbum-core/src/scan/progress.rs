//! `scan_progress` and the scanner's `album_changed`
//! (docs/03-media-and-scanning.md, "Progress and change events").

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, TryLockError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Event;
use crate::album::{Album, AlbumChanged, ChangeReason};
use crate::events::{Emitter, emit};

/// Where a scan is: the stages of docs/03-media-and-scanning.md,
/// "Stages", in the order they run (#317).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ScanPhase {
    /// Listing files, until the compare stage ends.
    Walking,
    /// Reading the key of each new file, to find moved photos.
    Matching,
    /// The facts pass: reading each new or changed file's details.
    Listing,
    /// The pixels pass: thumbnails and analysis.
    Reading,
    /// Reading info other programs wrote into the pictures (docs/03, "Read
    /// back").
    ReadBack,
    /// No scan is running.
    Idle,
}

impl ScanPhase {
    /// Whether the stage is counted by `step` of `step_total`.
    pub fn counts_steps(self) -> bool {
        matches!(self, Self::Matching | Self::Listing | Self::ReadBack)
    }

    /// The stage's name in the log.
    pub fn log_name(self) -> &'static str {
        match self {
            Self::Walking => "walk",
            Self::Matching => "moved-photo check",
            Self::Listing => "details pass",
            Self::Reading => "thumbnail pass",
            Self::ReadBack => "info read-back",
            Self::Idle => "idle",
        }
    }
}

/// The `scan_progress` event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ScanProgress {
    pub phase: ScanPhase,
    /// Supported files listed so far; final when the walk ends.
    pub found: u32,
    /// Files that need nothing more.
    pub done: u32,
    /// Files given a `scan_error` by this scan.
    pub failed: u32,
    /// Files the current stage has finished, while `matching`, `listing`
    /// or `read_back`; 0 otherwise.
    pub step: u32,
    /// Files the current stage has to do, while `matching`, `listing` or
    /// `read_back`; 0 otherwise.
    pub step_total: u32,
    /// True on the last event of a scan, including a cancelled one.
    pub finished: bool,
    /// True on the last event when the scan was cancelled.
    pub cancelled: bool,
}

impl Event for ScanProgress {
    const NAME: &'static str = "scan_progress";
}

/// The counts of the running (or last) scan, and the rate limit on telling
/// the page about them.
pub struct Progress {
    found: AtomicU32,
    done: AtomicU32,
    failed: AtomicU32,
    step: AtomicU32,
    step_total: AtomicU32,
    phase: Mutex<ScanPhase>,
    /// When the scan and its current stage began, and when the last
    /// progress line was logged.
    clock: Mutex<Clock>,
    last_sent: Mutex<Option<Instant>>,
    every: Duration,
    emitter: std::sync::Arc<dyn Emitter>,
    running: AtomicBool,
}

impl std::fmt::Debug for Progress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Progress")
            .field("now", &self.now(false, false))
            .finish_non_exhaustive()
    }
}

impl Progress {
    /// Progress sent through `emitter`, at most once per `every`.
    pub fn new(emitter: std::sync::Arc<dyn Emitter>, every: Duration) -> Self {
        Self {
            found: AtomicU32::new(0),
            done: AtomicU32::new(0),
            failed: AtomicU32::new(0),
            step: AtomicU32::new(0),
            step_total: AtomicU32::new(0),
            phase: Mutex::new(ScanPhase::Idle),
            clock: Mutex::new(Clock::new()),
            last_sent: Mutex::new(None),
            every,
            emitter,
            running: AtomicBool::new(false),
        }
    }

    /// A scan is about to start: [`Self::is_running`] is true from here,
    /// before [`Self::start`] sends anything.
    pub fn begin(&self) {
        self.running.store(true, Ordering::SeqCst);
    }

    /// A scan starts: counts to 0, phase `walking`.
    pub fn start(&self) {
        self.found.store(0, Ordering::SeqCst);
        self.done.store(0, Ordering::SeqCst);
        self.failed.store(0, Ordering::SeqCst);
        self.step.store(0, Ordering::SeqCst);
        self.step_total.store(0, Ordering::SeqCst);
        *self.phase.lock().unwrap_or_else(|p| p.into_inner()) = ScanPhase::Walking;
        *self.clock.lock().unwrap_or_else(|p| p.into_inner()) = Clock::new();
        tracing::info!(target: "scan", "scan started: walk");
        self.running.store(true, Ordering::SeqCst);
        self.tick();
    }

    /// `n` files listed so far.
    pub fn found(&self, n: usize) {
        self.found
            .store(u32::try_from(n).unwrap_or(u32::MAX), Ordering::SeqCst);
        self.tick();
    }

    /// The next stage begins, with `total` files to do. Logs how the
    /// stage before it went and what this one has ahead (#317).
    pub fn stage(&self, phase: ScanPhase, total: usize) {
        let total = u32::try_from(total).unwrap_or(u32::MAX);
        let before = {
            let mut p = self.phase.lock().unwrap_or_else(|p| p.into_inner());
            std::mem::replace(&mut *p, phase)
        };
        let (steps, counted) = (
            self.step.swap(0, Ordering::SeqCst),
            self.step_total.load(Ordering::SeqCst),
        );
        self.step_total.store(
            if phase.counts_steps() { total } else { 0 },
            Ordering::SeqCst,
        );
        let done = self.done.load(Ordering::SeqCst);
        let (took, before_total) = {
            let mut c = self.clock.lock().unwrap_or_else(|p| p.into_inner());
            let before_total = c.total;
            let took = c.next_stage();
            // The thumbnail pass's rate leaves out the files counted
            // before it began (the unchanged ones).
            c.base = if phase == ScanPhase::Reading { done } else { 0 };
            c.total = total;
            (took, before_total)
        };
        let found = self.found.load(Ordering::SeqCst);
        // A stage with nothing to do is not logged, so a small pass of the
        // folder watch writes few lines.
        match before {
            ScanPhase::Walking => tracing::info!(
                target: "scan",
                "walk done in {:.1} s: {found} files found",
                took.as_secs_f64()
            ),
            ScanPhase::Matching | ScanPhase::Listing | ScanPhase::ReadBack if counted > 0 => {
                tracing::info!(
                    target: "scan",
                    "{} done in {:.1} s: {steps} of {counted} files",
                    before.log_name(),
                    took.as_secs_f64()
                );
            }
            ScanPhase::Reading if before_total > 0 => tracing::info!(
                target: "scan",
                "{} done in {:.1} s: {before_total} files",
                before.log_name(),
                took.as_secs_f64()
            ),
            _ => {}
        }
        if total > 0 {
            tracing::info!(
                target: "scan",
                "{} started: {total} files",
                phase.log_name()
            );
        }
        self.tick();
    }

    /// One more file of the current stage is done.
    pub fn step(&self) {
        self.step.fetch_add(1, Ordering::SeqCst);
        self.tick();
    }

    /// `n` more files need nothing more; `failed` of them got a
    /// `scan_error`.
    pub fn done(&self, n: u32, failed: u32) {
        self.done.fetch_add(n, Ordering::SeqCst);
        self.failed.fetch_add(failed, Ordering::SeqCst);
        self.tick();
    }

    /// The scan ended: the last event, always sent.
    pub fn finish(&self, cancelled: bool) {
        let before = {
            let mut p = self.phase.lock().unwrap_or_else(|p| p.into_inner());
            std::mem::replace(&mut *p, ScanPhase::Idle)
        };
        let (took, whole) = {
            let mut c = self.clock.lock().unwrap_or_else(|p| p.into_inner());
            (c.next_stage(), c.scan.elapsed())
        };
        tracing::info!(
            target: "scan",
            "scan {} after {:.1} s, in the {} ({:.1} s): {} found, {} done, {} could not be read",
            if cancelled { "cancelled" } else { "finished" },
            whole.as_secs_f64(),
            before.log_name(),
            took.as_secs_f64(),
            self.found.load(Ordering::SeqCst),
            self.done.load(Ordering::SeqCst),
            self.failed.load(Ordering::SeqCst),
        );
        self.step.store(0, Ordering::SeqCst);
        self.step_total.store(0, Ordering::SeqCst);
        self.running.store(false, Ordering::SeqCst);
        // Under the lock, so an event another thread is still sending goes
        // out before this one, never after it.
        let mut sent = self.last_sent.lock().unwrap_or_else(|p| p.into_inner());
        emit(&*self.emitter, &self.now(true, cancelled));
        *sent = Some(Instant::now());
    }

    /// The counts now, as an event payload.
    pub fn now(&self, finished: bool, cancelled: bool) -> ScanProgress {
        ScanProgress {
            phase: *self.phase.lock().unwrap_or_else(|p| p.into_inner()),
            found: self.found.load(Ordering::SeqCst),
            done: self.done.load(Ordering::SeqCst),
            failed: self.failed.load(Ordering::SeqCst),
            step: self.step.load(Ordering::SeqCst),
            step_total: self.step_total.load(Ordering::SeqCst),
            finished,
            cancelled,
        }
    }

    /// True while a scan runs: from [`Self::begin`] or [`Self::start`]
    /// until [`Self::finish`], which clears it before it sends the last
    /// event.
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// Sends the counts unless an event went out less than `every` ago.
    ///
    /// The send happens under the lock and `every` is measured from the end
    /// of it, so events reach the emitter in order and at least `every`
    /// apart however long a thread is held up mid-send (#93). While another
    /// thread is sending, this tick is not due and returns at once.
    fn tick(&self) {
        // The log does not wait on the page: a send held up must not hold
        // up the 30-second line too.
        self.log_now();
        let mut last = match self.last_sent.try_lock() {
            Ok(last) => last,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => return,
        };
        if last.is_some_and(|t| t.elapsed() < self.every) {
            return;
        }
        emit(&*self.emitter, &self.now(false, false));
        *last = Some(Instant::now());
    }

    /// A line in the log every [`LOG_EVERY`] while a stage runs, so a scan
    /// that looks stuck shows where it is and how fast it goes (#317).
    fn log_now(&self) {
        let mut clock = match self.clock.try_lock() {
            Ok(c) => c,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => return,
        };
        if clock.logged.elapsed() < LOG_EVERY {
            return;
        }
        clock.logged = Instant::now();
        let secs = clock.stage.elapsed().as_secs_f64();
        let base = clock.base;
        drop(clock);
        let now = &self.now(false, false);
        let (n, of) = match now.phase {
            ScanPhase::Walking => (now.found, None),
            ScanPhase::Matching | ScanPhase::Listing | ScanPhase::ReadBack => {
                (now.step, Some(now.step_total))
            }
            ScanPhase::Reading => (now.done, Some(now.found)),
            ScanPhase::Idle => return,
        };
        let worked = if now.phase == ScanPhase::Reading {
            n.saturating_sub(base)
        } else {
            n
        };
        let rate = if secs > 0.0 {
            f64::from(worked) / secs
        } else {
            0.0
        };
        match of {
            Some(of) => tracing::info!(
                target: "scan",
                "{}: {n} of {of} files after {secs:.0} s ({rate:.0} a second)",
                now.phase.log_name()
            ),
            None => tracing::info!(
                target: "scan",
                "{}: {n} files found after {secs:.0} s",
                now.phase.log_name()
            ),
        }
    }
}

/// How often a running stage is logged.
pub const LOG_EVERY: Duration = Duration::from_secs(30);

/// When the scan and its stage began, and when the stage was last logged.
#[derive(Debug)]
struct Clock {
    scan: Instant,
    stage: Instant,
    logged: Instant,
    /// `done` when the thumbnail pass began.
    base: u32,
    /// The files the current stage was started with.
    total: u32,
}

impl Clock {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            scan: now,
            stage: now,
            logged: now,
            base: 0,
            total: 0,
        }
    }

    /// A stage ends: how long it took, and the next one's clock starts.
    fn next_stage(&mut self) -> Duration {
        let took = self.stage.elapsed();
        self.stage = Instant::now();
        self.logged = self.stage;
        took
    }
}

/// Tells the page the album changed (`album_changed`, reason `scan`, or
/// `watch` for the folder watcher's scans), at most once per `every` while
/// a scan writes, and once at the end.
pub struct Changes<'a> {
    album: &'a Album,
    emitter: &'a dyn Emitter,
    every: Duration,
    reason: ChangeReason,
    state: Mutex<ChangesState>,
}

#[derive(Default)]
struct ChangesState {
    dirty: bool,
    rekeyed: Vec<i64>,
    last: Option<Instant>,
    /// When the bursts were last worked out again.
    rebuilt: Option<Instant>,
    /// A send since then only rescored, so the end must rebuild.
    bursts_stale: bool,
}

/// While a scan writes, the bursts are worked out again at most this often
/// (docs/05-organising.md, "Loading and keeping in step"), and once more
/// when it ends.
pub const REBUILD_EVERY: Duration = Duration::from_millis(2000);

impl<'a> Changes<'a> {
    pub fn new(
        album: &'a Album,
        emitter: &'a dyn Emitter,
        every: Duration,
        reason: ChangeReason,
    ) -> Self {
        Self {
            album,
            emitter,
            every,
            reason,
            state: Mutex::new(ChangesState::default()),
        }
    }

    /// Rows were written; `rekeyed` lists photos whose content changed.
    pub fn changed(&self, rekeyed: impl IntoIterator<Item = i64>) {
        let mut s = self.state.lock().unwrap_or_else(|p| p.into_inner());
        s.dirty = true;
        s.rekeyed.extend(rekeyed);
        if s.last.is_none_or(|t| t.elapsed() >= self.every) {
            self.send(&mut s);
        }
    }

    /// The scan's last write: sends what has not been sent.
    pub fn flush(&self) {
        let mut s = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if s.dirty || s.bursts_stale {
            s.rebuilt = None;
            self.send(&mut s);
        }
    }

    /// Sends under the state lock; `every` runs from the end of the send,
    /// as for `scan_progress`.
    fn send(&self, s: &mut ChangesState) {
        // New, gone or re-read photos change the photo score's sharpness
        // list and the bursts, so they are worked out again before the page
        // re-runs its query (docs/05-organising.md, "Is the score
        // stored?"): the bursts at most every two seconds and at the end,
        // the scores every time.
        if s.rebuilt.is_none_or(|t| t.elapsed() >= REBUILD_EVERY) {
            self.album.index().rebuild();
            s.rebuilt = Some(Instant::now());
            s.bursts_stale = false;
        } else {
            self.album.index().rescore();
            s.bursts_stale = true;
        }
        let event = AlbumChanged {
            revision: self.album.next_revision(),
            reason: self.reason,
            rekeyed: std::mem::take(&mut s.rekeyed),
        };
        s.dirty = false;
        emit(self.emitter, &event);
        s.last = Some(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keeps every `scan_progress` it is sent.
    #[derive(Default)]
    struct Sent(Mutex<Vec<ScanProgress>>);

    impl Emitter for Sent {
        fn emit_json(&self, name: &'static str, payload: serde_json::Value) {
            if name == ScanProgress::NAME {
                self.0
                    .lock()
                    .unwrap()
                    .push(serde_json::from_value(payload).unwrap());
            }
        }
    }

    #[test]
    fn each_stage_has_its_own_count_and_the_thumbnail_pass_counts_done() {
        let sent = std::sync::Arc::new(Sent::default());
        let p = Progress::new(sent.clone(), Duration::ZERO);
        p.start();
        p.found(3);
        assert_eq!(p.now(false, false).phase, ScanPhase::Walking);

        p.stage(ScanPhase::Matching, 3);
        p.step();
        p.step();
        let now = p.now(false, false);
        assert_eq!(
            (now.phase, now.step, now.step_total),
            (ScanPhase::Matching, 2, 3)
        );

        // A new stage starts its count again.
        p.stage(ScanPhase::Listing, 2);
        p.step();
        let now = p.now(false, false);
        assert_eq!(
            (now.phase, now.step, now.step_total),
            (ScanPhase::Listing, 1, 2)
        );

        // The thumbnail pass is counted by `done` out of `found`.
        p.stage(ScanPhase::Reading, 2);
        p.done(1, 0);
        let now = p.now(false, false);
        assert_eq!(
            (now.phase, now.step, now.step_total, now.done, now.found),
            (ScanPhase::Reading, 0, 0, 1, 3)
        );

        p.finish(false);
        let all = sent.0.lock().unwrap();
        let last = all.last().unwrap();
        assert!(last.finished);
        assert_eq!(
            (last.phase, last.step, last.step_total),
            (ScanPhase::Idle, 0, 0)
        );
        // The stages reach the page in the order they run.
        let phases: Vec<ScanPhase> = all.iter().map(|e| e.phase).collect();
        assert!(phases.windows(2).all(|w| w[0] <= w[1]), "{phases:?}");
        for phase in [
            ScanPhase::Walking,
            ScanPhase::Matching,
            ScanPhase::Listing,
            ScanPhase::Reading,
        ] {
            assert!(phases.contains(&phase), "{phase:?} in {phases:?}");
        }
    }
}
