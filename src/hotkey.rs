//! Global start/stop hotkey.
//!
//! The press callback runs on a background thread and toggles the clicker
//! directly, so it never waits for the GUI to repaint. That matters while a
//! fullscreen game covers the window: the GUI thread may not get a frame (or
//! may sit in a vsync'd buffer swap), and a hotkey routed through it would be
//! late or lost.

use crate::config::Hotkey;

pub use imp::Hotkeys;

// ---------------------------------------------------------------------------
// Windows: own thread with its own message queue (RegisterHotKey with a NULL
// window posts WM_HOTKEY to the registering thread's queue).
// ---------------------------------------------------------------------------
#[cfg(windows)]
mod imp {
    use super::Hotkey;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::time::Duration;

    type Hwnd = isize;

    #[repr(C)]
    struct Msg {
        hwnd: Hwnd,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        pt_x: i32,
        pt_y: i32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn RegisterHotKey(hwnd: Hwnd, id: i32, mods: u32, vk: u32) -> i32;
        fn UnregisterHotKey(hwnd: Hwnd, id: i32) -> i32;
        fn GetMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
        fn PeekMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32, remove: u32) -> i32;
        fn PostThreadMessageW(thread: u32, msg: u32, wparam: usize, lparam: isize) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
    }

    const WM_HOTKEY: u32 = 0x0312;
    const WM_APP_SET: u32 = 0x8000 + 1; // WM_APP + 1: "a request is waiting"
    const PM_NOREMOVE: u32 = 0;
    const MOD_ALT: u32 = 0x1;
    const MOD_CONTROL: u32 = 0x2;
    const MOD_SHIFT: u32 = 0x4;
    const MOD_NOREPEAT: u32 = 0x4000; // holding the key doesn't auto-repeat-toggle
    const VK_F1: u32 = 0x70;
    const HOTKEY_ID: i32 = 1;

    type Request = (Option<Hotkey>, Sender<Result<(), String>>);

    pub struct Hotkeys {
        thread_id: u32,
        req_tx: Sender<Request>,
    }

    impl Hotkeys {
        pub fn new(on_press: impl Fn() + Send + 'static) -> Result<Self, String> {
            let (req_tx, req_rx) = mpsc::channel::<Request>();
            let (ready_tx, ready_rx) = mpsc::channel::<u32>();
            std::thread::Builder::new()
                .name("hotkey".into())
                .spawn(move || run(on_press, req_rx, ready_tx))
                .map_err(|e| e.to_string())?;
            let thread_id = ready_rx
                .recv_timeout(Duration::from_secs(2))
                .map_err(|_| "hotkey thread didn't start".to_owned())?;
            Ok(Self { thread_id, req_tx })
        }

        /// Register `hk` (replacing the previous one), or just unregister with `None`.
        pub fn set(&self, hk: Option<Hotkey>) -> Result<(), String> {
            let (tx, rx) = mpsc::channel();
            self.req_tx.send((hk, tx)).map_err(|_| "hotkey thread stopped".to_owned())?;
            if unsafe { PostThreadMessageW(self.thread_id, WM_APP_SET, 0, 0) } == 0 {
                return Err("hotkey thread stopped".to_owned());
            }
            rx.recv_timeout(Duration::from_secs(2))
                .map_err(|_| "hotkey thread didn't answer".to_owned())?
        }
    }

    fn run(on_press: impl Fn(), req_rx: Receiver<Request>, ready_tx: Sender<u32>) {
        let mut msg: Msg = unsafe { std::mem::zeroed() };
        // Make sure this thread has a message queue before anyone posts to it.
        unsafe { PeekMessageW(&mut msg, 0, 0, 0, PM_NOREMOVE) };
        let _ = ready_tx.send(unsafe { GetCurrentThreadId() });

        let mut registered = false;
        // GetMessageW returns 0 on WM_QUIT and -1 on error: stop on both.
        while unsafe { GetMessageW(&mut msg, 0, 0, 0) } > 0 {
            match msg.message {
                WM_HOTKEY if msg.wparam == HOTKEY_ID as usize => on_press(),
                WM_APP_SET => {
                    while let Ok((hk, reply)) = req_rx.try_recv() {
                        if registered {
                            unsafe { UnregisterHotKey(0, HOTKEY_ID) };
                            registered = false;
                        }
                        let res = match hk {
                            None => Ok(()),
                            Some(hk) => {
                                let mut mods = MOD_NOREPEAT;
                                if hk.ctrl {
                                    mods |= MOD_CONTROL;
                                }
                                if hk.shift {
                                    mods |= MOD_SHIFT;
                                }
                                if hk.alt {
                                    mods |= MOD_ALT;
                                }
                                let vk = VK_F1 + u32::from(hk.fkey.clamp(1, 12) - 1);
                                if unsafe { RegisterHotKey(0, HOTKEY_ID, mods, vk) } != 0 {
                                    registered = true;
                                    Ok(())
                                } else {
                                    let e = std::io::Error::last_os_error();
                                    Err(if e.raw_os_error() == Some(1409) {
                                        format!("{hk} is already used by another program")
                                    } else {
                                        format!("Couldn't register {hk}: {e}")
                                    })
                                }
                            }
                        };
                        let _ = reply.send(res);
                    }
                }
                _ => {}
            }
        }
    }
}

// ---------------------------------------------------------------------------
// macOS / Linux: the global-hotkey crate. Its event handler is called from
// its own event source (X11 thread / main run loop), not from an egui frame.
// ---------------------------------------------------------------------------
#[cfg(not(windows))]
mod imp {
    use super::Hotkey;
    use global_hotkey::hotkey::{Code, HotKey, Modifiers};
    use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
    use std::cell::Cell;

    pub struct Hotkeys {
        mgr: GlobalHotKeyManager,
        active: Cell<Option<HotKey>>,
    }

    impl Hotkeys {
        pub fn new(on_press: impl Fn() + Send + Sync + 'static) -> Result<Self, String> {
            let mgr = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
            GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
                if e.state == HotKeyState::Pressed {
                    on_press();
                }
            }));
            Ok(Self { mgr, active: Cell::new(None) })
        }

        pub fn set(&self, hk: Option<Hotkey>) -> Result<(), String> {
            if let Some(old) = self.active.take() {
                let _ = self.mgr.unregister(old);
            }
            let Some(hk) = hk else { return Ok(()) };
            let mut mods = Modifiers::empty();
            mods.set(Modifiers::CONTROL, hk.ctrl);
            mods.set(Modifiers::SHIFT, hk.shift);
            mods.set(Modifiers::ALT, hk.alt);
            let new = HotKey::new((!mods.is_empty()).then_some(mods), fkey_code(hk.fkey));
            self.mgr.register(new).map_err(|e| format!("Couldn't register {hk}: {e}"))?;
            self.active.set(Some(new));
            Ok(())
        }
    }

    fn fkey_code(n: u8) -> Code {
        match n {
            1 => Code::F1,
            2 => Code::F2,
            3 => Code::F3,
            4 => Code::F4,
            5 => Code::F5,
            7 => Code::F7,
            8 => Code::F8,
            9 => Code::F9,
            10 => Code::F10,
            11 => Code::F11,
            12 => Code::F12,
            _ => Code::F6,
        }
    }
}

// ---------------------------------------------------------------------------
// Elevation (Windows). A game running as administrator ignores clicks and
// hotkeys coming from a non-elevated program (UIPI), so offer a restart.
// ---------------------------------------------------------------------------

#[cfg(windows)]
pub fn is_elevated() -> bool {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn IsUserAnAdmin() -> i32;
    }
    unsafe { IsUserAnAdmin() != 0 }
}

#[cfg(not(windows))]
pub fn is_elevated() -> bool {
    true // not applicable: nothing to offer
}

/// Start a new elevated copy of this program (shows the UAC prompt).
/// Returns Ok once the new process is running; the caller should then exit.
#[cfg(windows)]
pub fn relaunch_elevated() -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: isize,
            op: *const u16,
            file: *const u16,
            params: *const u16,
            dir: *const u16,
            show: i32,
        ) -> isize;
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let exe = wide(exe.as_os_str());
    let op = wide("runas".as_ref());
    const SW_SHOWNORMAL: i32 = 1;
    let r = unsafe {
        ShellExecuteW(0, op.as_ptr(), exe.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL)
    };
    // > 32 means success; 5 (access denied) is what a declined UAC prompt gives.
    match r {
        r if r > 32 => Ok(()),
        5 => Err("Administrator restart cancelled".to_owned()),
        r => Err(format!("Couldn't restart as administrator (error {r})")),
    }
}

#[cfg(not(windows))]
pub fn relaunch_elevated() -> Result<(), String> {
    Err("Not supported on this platform".to_owned())
}
