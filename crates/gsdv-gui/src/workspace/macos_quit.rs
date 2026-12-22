//! Cmd+Q, the menu's Quit and the Dock's Quit on macOS. They end the process through AppKit's
//! `terminate:` without a close request, so nothing could ask about unsaved work. While work is
//! unsaved ([`hold`]) the app delegate answers `applicationShouldTerminate:` with "no" and
//! closes the window instead, which reaches the app as a close request like the close button.
use objc2::ffi::class_addMethod;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, NSObject, Sel};
use objc2::{class, msg_send, sel};
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether quitting has to ask first; written only by [`hold`], read by the delegate method.
static HELD: AtomicBool = AtomicBool::new(false);

/// `applicationShouldTerminate:`: 1 (terminate now) or, with unsaved work, 0 (cancel) after
/// asking the main window to close. Example: Cmd+Q over a draft -> 0 and the app's question.
extern "C-unwind" fn should_terminate(
    _this: *mut AnyObject,
    _selector: Sel,
    app: *mut AnyObject,
) -> usize {
    if !HELD.load(Ordering::Relaxed) || app.is_null() {
        return 1;
    }
    // SAFETY: AppKit calls this on the main thread with the NSApplication; both getters return
    // an NSWindow or nil, and `performClose:` takes any sender.
    unsafe {
        let mut window: Option<Retained<NSObject>> = msg_send![app, mainWindow];
        if window.is_none() {
            let windows: Retained<NSObject> = msg_send![app, windows];
            window = msg_send![&*windows, firstObject];
        }
        let Some(window) = window else {
            return 1;
        };
        let () = msg_send![&*window, performClose: app];
    }
    0
}

/// Say whether quitting has to ask first, e.g. a dirty draft -> hold(true); saved -> hold(false).
pub(super) fn hold(unsaved: bool) {
    HELD.store(unsaved, Ordering::Relaxed);
}

/// Hook the app delegate; once, on the main thread, when the native app is created. Example:
/// before it Cmd+Q ends the process at once, after it [`should_terminate`] decides.
pub(super) fn install() {
    // SAFETY: on the main thread of the running app; the method has the declared signature
    // (NSUInteger, self, _cmd, NSApplication). The delegate is set again because AppKit looks
    // its methods up when it is set.
    unsafe {
        let app: Retained<NSObject> = msg_send![class!(NSApplication), sharedApplication];
        let delegate: Option<Retained<NSObject>> = msg_send![&*app, delegate];
        let Some(delegate) = delegate else {
            return;
        };
        let class: *const AnyClass = msg_send![&*delegate, class];
        let method: Imp = std::mem::transmute(
            should_terminate as extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> usize,
        );
        let added = class_addMethod(
            class.cast_mut(),
            sel!(applicationShouldTerminate:),
            method,
            c"Q@:@".as_ptr(),
        );
        if !added.as_bool() {
            log::warn!("quit does not ask: the app delegate has its own answer already");
        }
        let () = msg_send![&*app, setDelegate: None::<&NSObject>];
        let () = msg_send![&*app, setDelegate: &*delegate];
    }
}
