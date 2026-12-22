use super::*;
use crate::data::WorkspaceActivity::{Busy, Error, Idle, Running, Waiting};

/// The activities a byte string signals to a fresh reader, e.g. one `state=idle` -> [Idle].
fn activities(bytes: &str) -> Vec<WorkspaceActivity> {
    ProgramStatus::default()
        .read(bytes.as_bytes())
        .into_iter()
        .filter_map(|signal| match signal {
            StatusSignal::Activity(activity) => Some(activity),
            StatusSignal::Children(_) | StatusSignal::Reply(_) => None,
        })
        .collect()
}

#[test]
fn a_report_cut_at_any_byte_reads_the_same() {
    let bytes = b"text\x1b[2K\x1b]7501;state=working:app=codex\x1b\\more\x1b]7501;state=blocked:kind=permission\x07\x1b]0;t\x07";
    for cut in 0..=bytes.len() {
        let mut status = ProgramStatus::default();
        let mut signals = status.read(&bytes[..cut]);
        signals.extend(status.read(&bytes[cut..]));
        assert_eq!(
            signals,
            [
                StatusSignal::Activity(Busy),
                StatusSignal::Activity(Waiting)
            ],
            "cut at {cut}"
        );
    }
    let mut status = ProgramStatus::default();
    let single: Vec<_> = bytes
        .iter()
        .flat_map(|byte| status.read(&[*byte]))
        .collect();
    assert_eq!(single.len(), 2);
}

#[test]
fn states_follow_the_records() {
    let report = |body: &str| format!("\x1b]7501;{body}\x1b\\");
    let all =
        |bodies: &[&str]| activities(&bodies.iter().map(|body| report(body)).collect::<String>());
    assert_eq!(all(&["state=done", "state=idle"]), [Idle]);
    assert_eq!(all(&["state=error", "state=clear"]), [Error, Running]);
    // A dialog beside the program: blocked while it shows, then the program's own state again.
    assert_eq!(
        all(&[
            "state=idle",
            "state=blocked:kind=permission:id=startup/trust",
            "state=clear:id=startup",
        ]),
        [Idle, Waiting, Idle]
    );
    // What a child failed at is not the program's failure.
    assert_eq!(all(&["state=working", "state=error:id=task-1"]), [Busy]);
    assert_eq!(
        all(&["state=napping", "msg=aGk=", "state=idle:id=a//b"]),
        []
    );
}

/// The reports of a real Claude whose background agent outlived its answer.
#[test]
fn a_program_waiting_for_its_child_stays_busy() {
    let bytes = b"\x1b]7501;state=working:app=claude-code:msg=c2xlZXA=\x07\
        \x1b]7501;state=working:app=claude-code:id=ae0cf820ba3f6d213:title=c2xlZXA=\x07\
        \x1b]7501;state=working:app=claude-code\x07\
        \x1b]7501;state=clear:id=ae0cf820ba3f6d213\x07\x1b]7501;state=done:app=claude-code\x07";
    assert_eq!(
        ProgramStatus::default().read(bytes),
        [
            StatusSignal::Activity(Busy),
            StatusSignal::Children(true),
            StatusSignal::Children(false),
            StatusSignal::Activity(Idle),
        ]
    );
}

#[test]
fn a_support_query_is_answered_with_its_terminator() {
    let signals = ProgramStatus::default().read(b"\x1b]7501;?\x07\x1b[c");
    let [StatusSignal::Reply(reply)] = signals.as_slice() else {
        panic!("{signals:?}");
    };
    assert!(reply.starts_with("\x1b]7501;?:states=") && reply.ends_with('\x07'));
}

#[test]
fn broken_reports_do_not_swallow_the_next_one() {
    let good = "\x1b]7501;state=working\x07";
    assert_eq!(activities(&format!("\x1b]7501;state=idle{good}")), [Busy]);
    assert_eq!(
        activities(&format!("\x1b]7501;state=idle\x18{good}")),
        [Busy]
    );
    let long = "x".repeat(MAX_SEQUENCE);
    assert_eq!(
        activities(&format!("\x1b]7501;msg={long}\x07{good}")),
        [Busy]
    );
}
