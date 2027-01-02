//! One run on a test machine for several jobs, e.g. t12, t14 and t15 of the same commit, deployed once:
//! which of them are over while it goes on, so that each K hears of its own tests as soon as they are.
use super::scene::Part;
use super::{Heard, Report, Verdict, line};
use std::collections::BTreeSet;
use std::time::Instant;

/// The jobs of a run that are not over yet, and what was heard so far.
pub(super) struct Parts {
    /// Those not told as over, e.g. [t14, t15].
    open: Vec<Part>,
    /// The tests that are over, e.g. {"tasks/重启后还在"}.
    over: BTreeSet<String>,
    /// Every line so far.
    lines: line::Collector,
    /// When the run began.
    begun: Instant,
}

impl Parts {
    /// Before the first line of a run for `parts`; a run for one job has none.
    pub(super) fn new(parts: &[Part]) -> Self {
        Self {
            open: parts.to_vec(),
            over: BTreeSet::new(),
            lines: line::Collector::default(),
            begun: Instant::now(),
        }
    }

    /// Take in what was heard. Example: Over("tasks") -> that one is over.
    pub(super) fn heard(&mut self, one: &Heard<'_>) {
        if self.open.is_empty() {
            return;
        }
        match one {
            Heard::Line(line) => self
                .lines
                .add(line, self.begun.elapsed().as_millis() as u64),
            Heard::Over(test) => {
                self.over.insert((*test).to_owned());
            }
        }
    }

    /// The jobs whose tests are all over now, each told once, with what came of every test so far; None
    /// while there is none. The last job is over with the run itself, which says so.
    /// Example: t12 [a], t14 [b, c]: a over -> ([t12], {a}); b and c over -> None, the run ends.
    pub(super) fn done(&mut self) -> Option<(Vec<Part>, Report)> {
        let over = |part: &Part| part.tests.iter().all(|test| self.over.contains(test));
        let (done, open): (Vec<Part>, Vec<Part>) = self.open.iter().cloned().partition(over);
        if done.is_empty() || open.is_empty() {
            return None;
        }
        self.open = open;
        let asked: Vec<String> = self.over.iter().cloned().collect();
        let at = self.begun.elapsed().as_millis() as u64;
        let silent = (Verdict::Broken, "没有给出结果");
        let mut report = self.lines.clone().finish(&asked, silent, at);
        // (Of a script that goes on there are results of single tests already.)
        report.tests.retain(|name, _| {
            let of = |test: &String| {
                let rest = name.strip_prefix(test.as_str());
                rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            };
            asked.iter().any(of)
        });
        Some((done, report))
    }
}
