//! Quit confirmation while terminals run (⌘Q, app menu Quit, Dock → Quit).
//!
//! ⌘Q and the app menu's Quit are the custom `quit` menu item, which calls
//! [`request_quit`]. Dock → Quit (and any other `-[NSApp terminate:]`) goes
//! through `applicationShouldTerminate:`, which tao's app delegate does not
//! implement: [`install_should_terminate`] adds it at startup. Both paths ask
//! the main window to show "Quit Ramuri?" when a terminal runs; the
//! dialog's Quit calls `confirm_quit`, which sets
//! [`AppState::quit_confirmed`](crate::AppState) and exits.

use std::sync::atomic::Ordering;

use ramuri_core::RunningProcess;
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::{windows, AppState};

/// What a quit request does.
#[derive(Debug, PartialEq, Eq)]
pub enum QuitDecision {
    /// Quit at once.
    Now,
    /// Ask first: these processes would be stopped; `true` when unsaved
    /// edits in Files would be lost.
    Ask(Vec<RunningProcess>, bool),
}

/// Quits at once when the user already confirmed, on logout / restart /
/// shutdown (which cannot wait for a dialog), or when nothing runs and no
/// edit is unsaved; asks otherwise.
pub fn quit_decision(
    confirmed: bool,
    logout: bool,
    processes: Vec<RunningProcess>,
    unsaved: bool,
) -> QuitDecision {
    if confirmed || logout || (processes.is_empty() && !unsaved) {
        QuitDecision::Now
    } else {
        QuitDecision::Ask(processes, unsaved)
    }
}

/// The decision for `app` right now. A core still starting or fatal has no
/// terminals: quit at once (the exit path waits for a starting core).
fn decide<R: Runtime>(app: &AppHandle<R>, logout: bool) -> QuitDecision {
    let Some(state) = app.try_state::<AppState>() else {
        return QuitDecision::Now;
    };
    let confirmed = state.quit_confirmed.load(Ordering::SeqCst);
    let processes = match state.core_if_ready() {
        Some(core) if !confirmed && !logout => core.running_processes(),
        _ => Vec::new(),
    };
    let unsaved = state.unsaved_edits.load(Ordering::SeqCst);
    quit_decision(confirmed, logout, processes, unsaved)
}

/// Marks the quit as confirmed, so a later `applicationShouldTerminate:`
/// does not ask again.
fn mark_confirmed<R: Runtime>(app: &AppHandle<R>) {
    if let Some(state) = app.try_state::<AppState>() {
        state.quit_confirmed.store(true, Ordering::SeqCst);
    }
}

/// Shows the main window and asks it to confirm stopping `processes` (and
/// dropping unsaved edits).
fn ask<R: Runtime>(app: &AppHandle<R>, processes: Vec<RunningProcess>, unsaved: bool) {
    windows::show_main(app);
    if let Err(err) = app.emit_to(
        windows::MAIN,
        "quit-requested",
        json!({ "processes": processes, "unsaved": unsaved }),
    ) {
        eprintln!("Ramuri: could not ask to confirm Quit: {err}");
    }
}

/// The Quit menu item (⌘Q): quits at once when nothing runs, otherwise shows
/// the main window with the confirmation.
pub fn request_quit<R: Runtime>(app: &AppHandle<R>) {
    match decide(app, false) {
        QuitDecision::Now => {
            mark_confirmed(app);
            app.exit(0);
        }
        QuitDecision::Ask(processes, unsaved) => ask(app, processes, unsaved),
    }
}

/// The user confirmed the dialog: quit; the exit path closes the terminals.
pub fn confirm_quit<R: Runtime>(app: &AppHandle<R>) {
    mark_confirmed(app);
    app.exit(0);
}

#[cfg(target_os = "macos")]
pub use macos::install_should_terminate;

/// No `applicationShouldTerminate:` outside macOS.
#[cfg(not(target_os = "macos"))]
pub fn install_should_terminate<R: Runtime>(_app: AppHandle<R>) {}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::{c_char, CStr};
    use std::sync::OnceLock;

    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
    use objc2::{ffi, msg_send, sel};
    use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager, NSUInteger};
    use tauri::{AppHandle, Runtime};

    use super::{ask, decide, mark_confirmed, QuitDecision};

    /// tao 0.37's `NSApplicationDelegate` class (`app_delegate.rs`).
    const DELEGATE_CLASS: &CStr = c"TaoAppDelegateParent";

    /// `NSApplicationTerminateReply` values.
    const NS_TERMINATE_CANCEL: NSUInteger = 0;
    const NS_TERMINATE_NOW: NSUInteger = 1;

    /// Objective-C type encoding of
    /// `- (NSUInteger)applicationShouldTerminate:(NSApplication *)sender`:
    /// returns `unsigned long` (`Q` on 64-bit), takes `self`, `_cmd`, `sender`.
    const SHOULD_TERMINATE_TYPES: &CStr = c"Q@:@";

    /// Apple event attribute with the reason of a quit (`AERegistry.h`).
    const KAE_QUIT_REASON: u32 = u32::from_be_bytes(*b"why?");
    /// `kAEQuitReason` values sent on logout / restart / shutdown (`AERegistry.h`).
    const KAE_LOG_OUT: u32 = u32::from_be_bytes(*b"logo");
    const KAE_REALLY_LOG_OUT: u32 = u32::from_be_bytes(*b"rlgo");
    const KAE_SHOW_RESTART_DIALOG: u32 = u32::from_be_bytes(*b"rrst");
    const KAE_SHOW_SHUTDOWN_DIALOG: u32 = u32::from_be_bytes(*b"rsdn");
    const KAE_RESTART: u32 = u32::from_be_bytes(*b"rest");
    const KAE_SHUT_DOWN: u32 = u32::from_be_bytes(*b"shut");
    const SESSION_END_REASONS: [u32; 6] = [
        KAE_LOG_OUT,
        KAE_REALLY_LOG_OUT,
        KAE_SHOW_RESTART_DIALOG,
        KAE_SHOW_SHUTDOWN_DIALOG,
        KAE_RESTART,
        KAE_SHUT_DOWN,
    ];

    /// Answers `applicationShouldTerminate:` (main thread only). A static
    /// cannot be generic over the runtime, so this holds a closure over the
    /// `AppHandle<R>`.
    type Handler = Box<dyn Fn() -> NSUInteger + Send + Sync>;
    static HANDLER: OnceLock<Handler> = OnceLock::new();

    /// True when the Apple event being handled is a quit caused by logout,
    /// restart or shutdown, which must not be blocked by a dialog.
    fn quitting_for_session_end() -> bool {
        let Some(event) = NSAppleEventManager::sharedAppleEventManager().currentAppleEvent() else {
            return false;
        };
        // SAFETY: `-[NSAppleEventDescriptor attributeDescriptorForKeyword:]`
        // takes an `AEKeyword` (a `FourCharCode`, `u32`) and returns a
        // nullable autoreleased descriptor, matching the declared types.
        // (objc2-foundation's typed binding needs its `objc2-core-services`
        // feature, which would add a crate to the build.)
        let reason: Option<Retained<NSAppleEventDescriptor>> =
            unsafe { msg_send![&*event, attributeDescriptorForKeyword: KAE_QUIT_REASON] };
        reason.is_some_and(|reason| SESSION_END_REASONS.contains(&reason.enumCodeValue()))
    }

    /// The `applicationShouldTerminate:` implementation added to tao's delegate.
    ///
    /// `extern "C"`: a panic must not unwind into AppKit. `decide` does not
    /// panic in practice; `catch_unwind` turns one into "quit now" so the app
    /// can never become unquittable.
    extern "C" fn should_terminate(
        _this: *mut AnyObject,
        _cmd: Sel,
        _sender: *mut AnyObject,
    ) -> NSUInteger {
        let answer = std::panic::AssertUnwindSafe(|| {
            HANDLER.get().map_or(NS_TERMINATE_NOW, |handler| handler())
        });
        std::panic::catch_unwind(answer).unwrap_or(NS_TERMINATE_NOW)
    }

    /// Adds `applicationShouldTerminate:` to tao's app delegate, so Dock →
    /// Quit confirms like ⌘Q. Call once, from `setup` (main thread, after the
    /// event loop registered the class). On failure Dock → Quit quits without
    /// asking (logged).
    pub fn install_should_terminate<R: Runtime>(app: AppHandle<R>) {
        let handler: Handler = Box::new(move || match decide(&app, quitting_for_session_end()) {
            QuitDecision::Now => {
                mark_confirmed(&app);
                NS_TERMINATE_NOW
            }
            QuitDecision::Ask(processes, unsaved) => {
                ask(&app, processes, unsaved);
                NS_TERMINATE_CANCEL
            }
        });
        if HANDLER.set(handler).is_err() {
            eprintln!("Ramuri: applicationShouldTerminate: already installed");
            return;
        }

        let Some(class) = AnyClass::get(DELEGATE_CLASS) else {
            eprintln!("Ramuri: {DELEGATE_CLASS:?} not found; Dock Quit will not confirm");
            return;
        };
        let selector = sel!(applicationShouldTerminate:);
        if class.instance_method(selector).is_some() {
            eprintln!(
                "Ramuri: app delegate already answers applicationShouldTerminate:; \
                 Dock Quit will not confirm"
            );
            return;
        }

        type ShouldTerminate = extern "C" fn(*mut AnyObject, Sel, *mut AnyObject) -> NSUInteger;
        // SAFETY: `Imp` is the untyped method pointer the runtime stores; the
        // runtime calls it with the signature given by `SHOULD_TERMINATE_TYPES`
        // ("Q@:@" = NSUInteger (id self, SEL _cmd, id sender)), which is
        // exactly `ShouldTerminate`. The C and C-unwind ABIs are the same
        // calling convention.
        let imp: Imp = unsafe {
            std::mem::transmute::<ShouldTerminate, Imp>(should_terminate as ShouldTerminate)
        };
        let types: *const c_char = SHOULD_TERMINATE_TYPES.as_ptr();
        // SAFETY: `class` is a registered class (from `objc_getClass`), so the
        // pointer is valid; `class_addMethod` is thread safe and only adds
        // a method the class does not define (checked above; it returns NO
        // otherwise). `types` is a static NUL-terminated string.
        let added = unsafe {
            ffi::class_addMethod(
                class as *const AnyClass as *mut AnyClass,
                selector,
                imp,
                types,
            )
        };
        if !added.as_bool() {
            eprintln!(
                "Ramuri: could not add applicationShouldTerminate:; Dock Quit will not confirm"
            );
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn quit_reason_codes_match_aeregistry() {
            assert_eq!(KAE_QUIT_REASON, 0x7768_793F);
            assert_eq!(KAE_LOG_OUT, 0x6C6F_676F);
            assert_eq!(KAE_SHUT_DOWN, 0x7368_7574);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ramuri_core::{RepoId, TerminalId};

    fn running() -> Vec<RunningProcess> {
        vec![RunningProcess {
            repo_id: RepoId(1),
            terminal_id: TerminalId(2),
            label: "npm run dev".into(),
        }]
    }

    #[test]
    fn quit_decision_now_when_nothing_runs() {
        assert_eq!(
            quit_decision(false, false, Vec::new(), false),
            QuitDecision::Now
        );
    }

    #[test]
    fn quit_decision_asks_when_running() {
        assert_eq!(
            quit_decision(false, false, running(), false),
            QuitDecision::Ask(running(), false)
        );
    }

    #[test]
    fn quit_decision_now_when_confirmed() {
        assert_eq!(
            quit_decision(true, false, running(), true),
            QuitDecision::Now
        );
    }

    #[test]
    fn quit_decision_asks_when_unsaved() {
        assert_eq!(
            quit_decision(false, false, vec![], true),
            QuitDecision::Ask(vec![], true)
        );
    }

    #[test]
    fn quit_decision_now_on_logout_even_unsaved() {
        assert_eq!(quit_decision(false, true, vec![], true), QuitDecision::Now);
    }

    #[test]
    fn quit_decision_now_on_logout() {
        assert_eq!(
            quit_decision(false, true, running(), false),
            QuitDecision::Now
        );
    }
}
