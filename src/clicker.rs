//! Background click worker. One thread per run; stopped via channel so even
//! hour-long intervals stop instantly (recv_timeout wakes on drop/send).
//!
//! `Clicker` is a cheap, cloneable handle: the GUI and the hotkey thread both
//! hold one and can start/stop it without going through each other.

use crate::config::{ClickType, MouseButton, Settings};
use eframe::egui;
use enigo::{Button, Coordinate, Direction, Enigo, Mouse};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How long a button is held down per click. Games sample the mouse once per
/// frame (or slower); a press and release sent back-to-back with no time in
/// between is usually never seen as "down" and the click is lost.
const HOLD: Duration = Duration::from_millis(30);

pub fn new_enigo() -> Result<Enigo, String> {
    let settings = enigo::Settings { linux_delay: 0, ..Default::default() };
    Enigo::new(&settings).map_err(|e| e.to_string())
}

#[derive(Clone)]
pub struct Clicker(Arc<Inner>);

struct Inner {
    running: AtomicBool,
    /// Clicks sent in the current (or last) run.
    clicks: AtomicU64,
    stop_tx: Mutex<Option<Sender<()>>>,
    /// What the next run uses; kept in sync with the GUI's working copy.
    settings: Mutex<Settings>,
    /// First input error of the current run, for the GUI's status line.
    error: Mutex<Option<String>>,
    repaint: egui::Context,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Clicker {
    pub fn new(settings: Settings, repaint: egui::Context) -> Self {
        Self(Arc::new(Inner {
            running: AtomicBool::new(false),
            clicks: AtomicU64::new(0),
            stop_tx: Mutex::new(None),
            settings: Mutex::new(settings),
            error: Mutex::new(None),
            repaint,
        }))
    }

    pub fn is_running(&self) -> bool {
        self.0.running.load(Ordering::Acquire)
    }

    pub fn clicks(&self) -> u64 {
        self.0.clicks.load(Ordering::Relaxed)
    }

    pub fn set_settings(&self, s: &Settings) {
        let mut cur = lock(&self.0.settings);
        if *cur != *s {
            *cur = s.clone();
        }
    }

    pub fn take_error(&self) -> Option<String> {
        lock(&self.0.error).take()
    }

    /// Start if stopped, stop if running. Safe to call from any thread.
    pub fn toggle(&self) {
        let mut stop_tx = lock(&self.0.stop_tx);
        if self.is_running() {
            *stop_tx = None; // dropping the sender wakes the worker immediately
        } else {
            *stop_tx = Some(self.spawn());
        }
        drop(stop_tx);
        self.0.repaint.request_repaint();
    }

    pub fn stop(&self) {
        *lock(&self.0.stop_tx) = None;
    }

    fn spawn(&self) -> Sender<()> {
        let s = lock(&self.0.settings).clone();
        let (tx, rx) = mpsc::channel::<()>();
        self.0.running.store(true, Ordering::Release);
        self.0.clicks.store(0, Ordering::Relaxed);
        *lock(&self.0.error) = None;

        let interval = s.interval();
        let button = match s.button {
            MouseButton::Left => Button::Left,
            MouseButton::Right => Button::Right,
            MouseButton::Middle => Button::Middle,
        };
        let clicks_per_tick: u32 = if s.click_type == ClickType::Double { 2 } else { 1 };
        // Each click is down, hold, up (+ gap before a double-click's 2nd click),
        // so keep all of it inside one interval for fast click rates.
        let hold = HOLD.min(interval / (2 * clicks_per_tick));
        let limit = (!s.repeat_until_stopped).then_some(s.repeat_count.max(1));
        let pos = s.use_fixed_pos.then_some((s.x, s.y));
        let inner = self.0.clone();

        std::thread::Builder::new()
            .name("clicker".into())
            .spawn(move || {
                let report = |e: String| {
                    let mut err = lock(&inner.error);
                    if err.is_none() {
                        *err = Some(e);
                        inner.repaint.request_repaint();
                    }
                };
                match new_enigo() {
                    Err(e) => report(format!("Can't simulate input: {e}")),
                    Ok(mut enigo) => {
                        let mut done = 0u32;
                        let mut next = Instant::now();
                        loop {
                            if let Some((x, y)) = pos {
                                let _ = enigo.move_mouse(x, y, Coordinate::Abs);
                            }
                            for i in 0..clicks_per_tick {
                                if i > 0 {
                                    std::thread::sleep(hold);
                                }
                                match click(&mut enigo, button, hold) {
                                    Ok(()) => {
                                        inner.clicks.fetch_add(1, Ordering::Relaxed);
                                    }
                                    Err(e) => report(blocked_msg(e)),
                                }
                            }
                            done += 1;
                            if limit.is_some_and(|l| done >= l) {
                                break;
                            }
                            // Fixed-deadline scheduling: no drift from click latency.
                            next += interval;
                            let now = Instant::now();
                            if next < now {
                                next = now; // fell behind, don't burst to catch up
                            }
                            match rx.recv_timeout(next - now) {
                                Err(RecvTimeoutError::Timeout) => continue,
                                _ => break, // stop requested or sender dropped
                            }
                        }
                    }
                }
                inner.running.store(false, Ordering::Release);
                inner.repaint.request_repaint();
            })
            .expect("spawn clicker thread");
        tx
    }
}

/// Press, hold, release — as separate input events, so the target sees the
/// button down for at least one of its frames.
fn click(enigo: &mut Enigo, button: Button, hold: Duration) -> Result<(), String> {
    let down = enigo.button(button, Direction::Press);
    if !hold.is_zero() {
        std::thread::sleep(hold);
    }
    // Always try to release, even if the press reported an error.
    let up = enigo.button(button, Direction::Release);
    down.and(up).map_err(|e| e.to_string())
}

fn blocked_msg(e: String) -> String {
    if cfg!(windows) {
        "Clicks blocked: the game may run as admin. Try \"Restart as admin\".".to_owned()
    } else {
        format!("Click failed: {e}")
    }
}
