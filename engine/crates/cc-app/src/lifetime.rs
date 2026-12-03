//! When the shell ends: with its window.
//!
//! Two signs tell that the window is gone. The browser process the shell started ends; or the
//! page stops sending its heartbeat (`POST /api/alive`, every 5 seconds). This module is the
//! rule alone, as a function of the clock and those two signs, so that it can be tested without
//! waiting.

use std::time::{Duration, Instant};

/// How long the page has to send its first heartbeat.
pub const START_ALLOWANCE: Duration = Duration::from_secs(60);
/// How long the heartbeat may stay silent once it has been heard.
pub const HEARTBEAT_ALLOWANCE: Duration = Duration::from_secs(20);
/// A browser process that ends this soon did not close a window: it found a browser already
/// running on the same profile, handed the page over to it, and left.
pub const HANDOFF: Duration = Duration::from_secs(5);
/// Two looks at the clock this far apart mean the machine slept (or the process was stopped) in
/// between, not that the page was silent all that time.
const SLEEP_GAP: Duration = Duration::from_secs(10);

/// The browser process behind the window, as last seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Process {
    /// There is none to watch: the page is in the default browser, or `--serve-only`.
    None,
    Running,
    Ended,
}

/// Why the shell ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    WindowClosed,
    HeartbeatStopped,
    /// No page ever said it was alive.
    NeverConnected,
    /// The person asked to restart into a new version.
    Restarting,
}

impl End {
    pub fn describe(self) -> &'static str {
        match self {
            End::WindowClosed => "the window was closed",
            End::HeartbeatStopped => "the page stopped answering",
            End::NeverConnected => "no page connected",
            End::Restarting => "restarting into the new version",
        }
    }
}

#[derive(Clone)]
pub struct Lifetime {
    started: Instant,
    /// `--serve-only`: nothing was opened, so nothing is expected until a page shows up.
    serve_only: bool,
    /// The browser process is the shell's own and still tells whether the window is open.
    watching: bool,
    last_look: Instant,
    /// When the machine last woke up, if it slept during this run.
    woke: Option<Instant>,
}

impl Lifetime {
    pub fn new(now: Instant, serve_only: bool, has_process: bool) -> Lifetime {
        Lifetime { started: now, serve_only, watching: has_process, last_look: now, woke: None }
    }

    /// True once the browser process ended too soon to have been the window (see `HANDOFF`).
    pub fn handed_off(&self, has_process: bool) -> bool {
        has_process && !self.watching
    }

    /// Looks at the signs. `Some` when the shell should end now.
    ///
    /// While the shell's own browser process runs, the window exists and the shell stays,
    /// heartbeat or not: a browser slows the timers of a minimized window down to one a minute
    /// and may freeze the page altogether, and a window that comes back must find its server.
    /// The heartbeat rules when there is no such process to ask.
    pub fn look(&mut self, now: Instant, process: Process, last_alive: Option<Instant>) -> Option<End> {
        if now.saturating_duration_since(self.last_look) > SLEEP_GAP {
            self.woke = Some(now);
        }
        self.last_look = now;

        if self.watching {
            match process {
                Process::Running => return None,
                Process::Ended if now.saturating_duration_since(self.started) > HANDOFF => {
                    return Some(End::WindowClosed);
                }
                Process::Ended | Process::None => self.watching = false,
            }
        }

        let (since, allowance) = match last_alive {
            Some(at) => (at, HEARTBEAT_ALLOWANCE),
            None if self.serve_only => return None,
            None => (self.started, START_ALLOWANCE),
        };
        // After a sleep the page needs a moment to wake up too: it gets the time of a start.
        let (since, allowance) = match self.woke {
            Some(woke) if woke > since => (woke, START_ALLOWANCE),
            _ => (since, allowance),
        };
        if now.saturating_duration_since(since) <= allowance {
            None
        } else if last_alive.is_some() {
            Some(End::HeartbeatStopped)
        } else {
            Some(End::NeverConnected)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    /// Looks once a second from `from` to `to` seconds after `t0`, as the shell's loop does, and
    /// returns the first verdict with the second it came at.
    fn run(
        life: &mut Lifetime,
        t0: Instant,
        (from, to): (u64, u64),
        process: impl Fn(u64) -> Process,
        alive: impl Fn(u64) -> Option<u64>,
    ) -> Option<(u64, End)> {
        (from..=to)
            .find_map(|t| life.look(t0 + s(t), process(t), alive(t).map(|a| t0 + s(a))).map(|end| (t, end)))
    }

    #[test]
    fn closing_the_window_ends_the_shell() {
        let t0 = Instant::now();
        let mut life = Lifetime::new(t0, false, true);
        let process = |t| if t < 300 { Process::Running } else { Process::Ended };
        let end = run(&mut life, t0, (1, 400), process, |t| Some(t - t % 5));
        assert_eq!(end, Some((300, End::WindowClosed)));
    }

    #[test]
    fn a_running_window_keeps_the_shell_through_any_silence() {
        // Minimized for an hour: the browser throttles the page and no heartbeat comes.
        let t0 = Instant::now();
        let mut life = Lifetime::new(t0, false, true);
        assert_eq!(run(&mut life, t0, (1, 3600), |_| Process::Running, |_| Some(30)), None);
        // Not even the first heartbeat is needed while the window is there.
        let mut life = Lifetime::new(t0, false, true);
        assert_eq!(run(&mut life, t0, (1, 3600), |_| Process::Running, |_| None), None);
    }

    #[test]
    fn a_browser_that_leaves_at_once_handed_the_page_over() {
        // It ended in the first seconds: the window lives in another browser process, and only
        // the heartbeat tells when it closes.
        let t0 = Instant::now();
        let mut life = Lifetime::new(t0, false, true);
        let process = |t| if t < 2 { Process::Running } else { Process::Ended };
        let alive = |t: u64| (t >= 3).then(|| (t - t % 5).clamp(3, 100));
        assert!(!life.handed_off(true));
        let end = run(&mut life, t0, (1, 400), process, alive);
        assert!(life.handed_off(true));
        assert_eq!(end, Some((121, End::HeartbeatStopped)), "20 s after the last heartbeat at 100");
    }

    #[test]
    fn the_handoff_window_is_five_seconds() {
        let t0 = Instant::now();
        let mut at_five = Lifetime::new(t0, false, true);
        assert_eq!(at_five.look(t0 + s(5), Process::Ended, None), None);
        let mut after_five = Lifetime::new(t0, false, true);
        assert_eq!(
            after_five.look(t0 + Duration::from_millis(5001), Process::Ended, None),
            Some(End::WindowClosed)
        );
    }

    #[test]
    fn without_a_process_the_heartbeat_rules() {
        let t0 = Instant::now();
        // A page that never connects: 60 seconds, then the end.
        let mut life = Lifetime::new(t0, false, false);
        assert_eq!(
            run(&mut life, t0, (1, 400), |_| Process::None, |_| None),
            Some((61, End::NeverConnected))
        );
        // A page that beats every 5 seconds until 200: 20 seconds after the last one.
        let mut life = Lifetime::new(t0, false, false);
        let alive = |t: u64| (t >= 50).then(|| (t - t % 5).min(200));
        assert_eq!(
            run(&mut life, t0, (1, 400), |_| Process::None, alive),
            Some((221, End::HeartbeatStopped))
        );
        // A first heartbeat late in the first minute is in time, and then the 20 seconds count.
        let mut life = Lifetime::new(t0, false, false);
        assert_eq!(
            run(&mut life, t0, (1, 400), |_| Process::None, |t| (t >= 59).then_some(59)),
            Some((80, End::HeartbeatStopped))
        );
    }

    #[test]
    fn serve_only_waits_for_ever_until_a_page_has_come_and_gone() {
        let t0 = Instant::now();
        let mut life = Lifetime::new(t0, true, false);
        assert_eq!(run(&mut life, t0, (1, 100_000), |_| Process::None, |_| None), None);
        let mut life = Lifetime::new(t0, true, false);
        let alive = |t: u64| (t >= 5000).then(|| (t - t % 5).min(5100));
        assert_eq!(
            run(&mut life, t0, (1, 100_000), |_| Process::None, alive),
            Some((5121, End::HeartbeatStopped))
        );
    }

    #[test]
    fn a_machine_that_slept_gives_the_page_time_to_wake() {
        // The heartbeat was fine until 100; the machine then slept for an hour. On the first
        // look after waking the last heartbeat is an hour old, and that must not end the shell.
        let t0 = Instant::now();
        let mut life = Lifetime::new(t0, false, false);
        let before = |t: u64| Some(t - t % 5);
        assert_eq!(run(&mut life, t0, (1, 100), |_| Process::None, before), None);
        let woke = 3700;
        // The page wakes too and beats again: the shell goes on.
        let mut lucky = life.clone();
        let after = |t: u64| Some(if t < woke + 8 { 100 } else { t - t % 5 });
        assert_eq!(run(&mut lucky, t0, (woke, woke + 600), |_| Process::None, after), None);
        // The page did not survive: the shell ends a minute after waking, not at once and not never.
        assert_eq!(
            run(&mut life, t0, (woke, woke + 600), |_| Process::None, |_| Some(100)),
            Some((woke + 61, End::HeartbeatStopped))
        );
    }

    #[test]
    fn a_clock_that_does_not_advance_is_harmless() {
        let t0 = Instant::now();
        let mut life = Lifetime::new(t0, false, false);
        // An earlier instant than the last look, as a heartbeat stamped after `now` was read.
        assert_eq!(life.look(t0 + s(10), Process::None, Some(t0 + s(11))), None);
        assert_eq!(life.look(t0 + s(9), Process::None, Some(t0 + s(11))), None);
    }
}
