//! Runs the quit hook of `macos_quit.rs` in a real macOS window, for
//! `tests/e2e/system/gui_macos_quit.sh`. Unsaved: AppKit's `terminate:` (what Cmd+Q sends) comes
//! back as a close request and the app goes on; nothing unsaved: it ends the process.
//! Prints `asked`, then `ending`; `not asked` when the first quit was lost.

#[cfg(target_os = "macos")]
#[path = "../src/workspace/macos_quit.rs"]
mod macos_quit;

/// Drives the two quits by frame time.
#[cfg(target_os = "macos")]
#[derive(Default)]
struct Probe {
    /// Whether the first quit was sent.
    sent: bool,
    /// Whether the second quit was sent.
    ended: bool,
    /// Whether the first came back as a close request.
    asked: bool,
}

#[cfg(target_os = "macos")]
impl eframe::App for Probe {
    /// One quit after a second (held), another a second later (free).
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        use objc2::{MainThreadMarker, class, msg_send, runtime::NSObject};
        ctx.request_repaint();
        if ctx.input(|input| input.viewport().close_requested()) && !self.asked {
            self.asked = true;
            println!("asked");
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        let time = ctx.input(|input| input.time);
        let quit = (time > 1.0 && !self.sent) || (time > 2.0 && !self.ended);
        if !quit {
            return;
        }
        macos_quit::hold(!self.sent);
        if self.sent {
            self.ended = true;
            println!("{}", if self.asked { "ending" } else { "not asked" });
        }
        self.sent = true;
        MainThreadMarker::new().expect("the main thread");
        // SAFETY: on the main thread; `terminate:` takes any sender. Performed from the run
        // loop, as a menu item's action is.
        unsafe {
            let app: objc2::rc::Retained<NSObject> =
                msg_send![class!(NSApplication), sharedApplication];
            let none: Option<&NSObject> = None;
            let () = msg_send![&*app, performSelector: objc2::sel!(terminate:),
                withObject: none, afterDelay: 0.0f64];
        }
    }

    /// An empty window.
    fn ui(&mut self, _ui: &mut egui::Ui, _frame: &mut eframe::Frame) {}
}

/// Open the window and run the probe.
#[cfg(target_os = "macos")]
fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([200.0, 100.0]),
        ..Default::default()
    };
    eframe::run_native(
        "quit probe",
        options,
        Box::new(|_| {
            macos_quit::install();
            Ok(Box::<Probe>::default())
        }),
    )
}

/// Nothing to check elsewhere: quitting is a close request there.
#[cfg(not(target_os = "macos"))]
fn main() {}
