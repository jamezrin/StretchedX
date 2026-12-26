//! A global shortcut on the existing UI message loop, even with no visible window.

use std::{any::Any, cell::RefCell, collections::HashMap, rc::Rc};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::{
            Input::KeyboardAndMouse::{
                MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey,
                VK_F11, VK_HOME, VK_R,
            },
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, HWND_MESSAGE, WM_CLOSE, WM_HOTKEY,
            },
        },
    },
    core::w,
};

use crate::{error::AppError, settings::RestoreShortcut};

type Callbacks = HashMap<usize, Rc<dyn Fn()>>;

// Each replacement gets its own window, so a failed registration leaves the old one working.
// Keeping callbacks on their owner thread also avoids passing Rust pointers through Win32.
thread_local! {
    static CALLBACKS: RefCell<Callbacks> = RefCell::default();
}

const ID: usize = 1;

struct Registration {
    window: HWND,
}

impl Drop for Registration {
    fn drop(&mut self) {
        CALLBACKS.with_borrow_mut(|callbacks| callbacks.remove(&(self.window.0 as usize)));
        // SAFETY: this guard owns the message window and stays on the creating thread.
        // On a partial setup, removing a missing hotkey or subclass is harmless.
        unsafe {
            let _ = UnregisterHotKey(Some(self.window), ID as i32);
            let _ = RemoveWindowSubclass(self.window, Some(receive), ID);
            let _ = DestroyWindow(self.window);
        }
    }
}

unsafe extern "system" fn receive(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    match message {
        WM_HOTKEY if wparam.0 == ID => {
            let restore =
                CALLBACKS.with_borrow(|callbacks| callbacks.get(&(window.0 as usize)).cloned());
            if let Some(restore) = restore {
                restore();
            }
            LRESULT(0)
        }
        // Only the registration guard should end the lifetime of this window.
        WM_CLOSE => LRESULT(0),
        // SAFETY: pass the original window message down the subclass chain.
        _ => unsafe { DefSubclassProc(window, message, wparam, lparam) },
    }
}

pub fn register(
    shortcut: RestoreShortcut,
    restore: Box<dyn Fn()>,
) -> Result<Box<dyn Any>, AppError> {
    let (modifier, key) = match shortcut {
        RestoreShortcut::CtrlAltR => (MOD_ALT, VK_R),
        RestoreShortcut::CtrlShiftF11 => (MOD_SHIFT, VK_F11),
        RestoreShortcut::CtrlAltHome => (MOD_ALT, VK_HOME),
    };
    let failed = || {
        AppError::backend(
            "shortcut_failed",
            "The desktop shortcut couldn’t be set up.",
            None,
        )
    };
    // SAFETY: STATIC is a system class. The window has no visible surface or borrowed data.
    let window = unsafe {
        CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            w!(""),
            Default::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
    }
    .map_err(|_| failed())?;
    let registration = Registration { window };
    // SAFETY: the window is ours, on this thread, and the callback is a static function.
    unsafe {
        if !SetWindowSubclass(window, Some(receive), ID, 0).as_bool() {
            return Err(failed());
        }
        RegisterHotKey(
            Some(window),
            ID as i32,
            MOD_CONTROL | modifier | MOD_NOREPEAT,
            u32::from(key.0),
        )
        .map_err(|error| {
            AppError::backend(
                "shortcut_unavailable",
                "This shortcut isn’t available. Choose another one.",
                Some(i64::from(error.code().0)),
            )
        })?;
    }
    CALLBACKS.with_borrow_mut(|callbacks| callbacks.insert(window.0 as usize, Rc::from(restore)));
    Ok(Box::new(registration))
}
