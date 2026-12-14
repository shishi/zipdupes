use crate::language::trf;
use std::{
    io::{self, IsTerminal},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

pub struct Progress {
    start: Instant,
    visible: bool,
}

impl Progress {
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
            visible: io::stderr().is_terminal(),
        }
    }

    pub fn phase(&self, label: &'static str, total: Option<usize>) -> Phase<'_> {
        let phase = Phase {
            progress: self,
            label,
            total,
            start: Instant::now(),
            done: AtomicUsize::new(0),
            last_second: AtomicUsize::new(0),
        };
        if self.visible && total != Some(0) {
            phase.show(0, false);
        }
        phase
    }
}

pub struct Phase<'a> {
    progress: &'a Progress,
    label: &'static str,
    total: Option<usize>,
    start: Instant,
    done: AtomicUsize,
    last_second: AtomicUsize,
}

impl Phase<'_> {
    pub fn tick(&self) {
        if !self.progress.visible {
            return;
        }
        self.done.fetch_add(1, Ordering::Relaxed);
        let seconds = self.start.elapsed().as_secs() as usize;
        if seconds > self.last_second.load(Ordering::Relaxed)
            && self.last_second.fetch_max(seconds, Ordering::Relaxed) < seconds
        {
            self.show(self.done.load(Ordering::Relaxed), false);
        }
    }

    pub fn finish(self) {
        if self.progress.visible {
            self.show(self.done.load(Ordering::Relaxed), true);
        }
    }

    fn show(&self, done: usize, finished: bool) {
        let line = status(
            self.label,
            done,
            self.total,
            self.progress.start.elapsed(),
            self.start.elapsed(),
        );
        if finished || self.total.is_none() {
            eprintln!("{line}");
        } else {
            eprint!("{line}\r");
        }
    }
}

fn status(
    label: &str,
    done: usize,
    total: Option<usize>,
    elapsed: Duration,
    phase: Duration,
) -> String {
    let elapsed = clock(elapsed.as_secs());
    let count = match total {
        Some(total) => format!("{done}/{total}"),
        None => done.to_string(),
    };
    let remaining = match total {
        Some(n) if done > 0 => {
            let time = clock(estimate(phase, done, n));
            trf!(" · remaining ~{time}", "・残り約 {time}")
        }
        _ => String::new(),
    };
    trf!(
        "{label} {count} · elapsed {elapsed}{remaining}",
        "{label} {count} 件・経過 {elapsed}{remaining}"
    )
}

fn estimate(elapsed: Duration, done: usize, total: usize) -> u64 {
    (elapsed.as_secs_f64() * (total - done) as f64 / done as f64).ceil() as u64
}

fn clock(seconds: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remaining_time_uses_only_the_current_phase() {
        let line = status(
            "Reading",
            2,
            Some(5),
            Duration::from_secs(3661),
            Duration::from_secs(9),
        );
        assert!(line.contains("2/5"));
        assert!(line.contains("01:01:01"));
        assert!(line.contains("00:00:14"));
    }

    #[test]
    fn no_estimate_without_a_total_or_completed_work() {
        for (done, total) in [(5, None), (0, Some(5)), (0, Some(0))] {
            let line = status(
                "Reading",
                done,
                total,
                Duration::from_secs(7),
                Duration::ZERO,
            );
            assert_eq!(line.matches(':').count(), 2);
        }
    }
}
