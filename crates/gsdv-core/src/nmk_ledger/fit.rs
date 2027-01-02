//! What a K says of the machines its tests need, one [`Want`] per machine, and which machines do. The
//! words are the project's own: gsdv only compares them with the name and the `tags` of each machine.
//! Nobody works out for the K what its tests need; what it said last is kept per test ([`Said`]), so that
//! tests run again later need the same.
use super::queue::{Job, Occupied, Work, machines_of, place_of};
use crate::lease::{Claims, whole_machine};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The word that every machine fulfils, e.g. `--machine any`.
pub const ANY: &str = "any";
/// Minutes a script that says nothing about it may take.
const MINUTES: u64 = 30;

/// One machine a job needs, e.g. an x86 one with a screen, of which it takes svc-a.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Want {
    /// What it has to be, every word of it: tags, a name, or [`ANY`], e.g. "ui,x86".
    pub is: String,
    /// What is taken of it, e.g. {"svc-a": Shared}.
    pub takes: Claims,
}

/// The same as a command says it, e.g. `--machine x86 --takes svc-a`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    /// What it has to be, as [`condition`] writes it.
    pub is: String,
    /// `--takes`; None: not said.
    pub takes: Option<Claims>,
}

/// What the first lines of a test script say, e.g. `# needs: x86`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Written {
    /// `resources:`; None: not said.
    pub takes: Option<Claims>,
    /// `needs:`, e.g. ["x86"].
    pub needs: Vec<String>,
    /// `minutes:`; None: not said.
    pub minutes: Option<u64>,
}

/// What a test needs to run, e.g. one x86 machine for 20 minutes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    /// Its machines, the one under test first.
    pub machines: Vec<Want>,
    /// Longest it may take, e.g. 20.
    pub minutes: u64,
}

/// The words of a condition. Example: "x86, ui" -> [x86, ui].
pub fn words(text: &str) -> impl Iterator<Item = &str> {
    let words = text.split([',', '，', '、']).map(str::trim);
    words.filter(|word| !word.is_empty())
}

/// One condition out of all the words, each once and sorted; `any` only when nothing else is said.
/// Example: [x86, any, ui, x86] -> "ui,x86"; [any] and [] -> "any".
pub fn condition<'a>(words: impl Iterator<Item = &'a str>) -> String {
    let words: BTreeSet<&str> = words.filter(|word| *word != ANY).collect();
    match words.is_empty() {
        true => ANY.to_owned(),
        false => words.into_iter().collect::<Vec<_>>().join(","),
    }
}

/// Both conditions at once. Example: ("any", "x86") -> "x86".
fn both(a: &str, b: &str) -> String {
    condition(words(a).chain(words(b)))
}

/// The conditions of several machines in the words of the command line.
/// Example: [x86, any] -> "--machine x86 --machine any".
pub fn flags<'a>(machines: impl Iterator<Item = &'a str>) -> String {
    let flags = machines.map(|is| format!("--machine {is}"));
    flags.collect::<Vec<_>>().join(" ")
}

impl Said {
    /// What a test needs, out of what its command says (`asked`, `minutes`), its script (`written`, of gsdv's own
    /// tests only), and what was said of it `before`. The script counts first; what neither says is as
    /// before, and a script that says nothing takes a whole machine for 30 minutes.
    /// Err: what is missing. Example: ([x86], None, None, None) -> Err("`--takes`、`--minutes`").
    pub fn settle(
        asked: &[Asked],
        minutes: Option<u64>,
        written: Option<&Written>,
        before: Option<&Said>,
    ) -> Result<Self, String> {
        let before = before.filter(|before| before.machines.len() == asked.len());
        let needs = written.map_or("".to_owned(), |written| written.needs.join(","));
        let machines = asked.iter().enumerate().map(|(at, one)| {
            let takes = written.and_then(|written| written.takes.clone());
            let takes = takes.or_else(|| one.takes.clone());
            let takes = takes.or_else(|| Some(before?.machines[at].takes.clone()));
            let takes = takes.or_else(|| written.map(|_| whole_machine()));
            takes.map(|takes| Want {
                is: both(&one.is, &needs),
                takes,
            })
        });
        let machines: Option<Vec<Want>> = machines.collect();
        let minutes = written.and_then(|written| written.minutes).or(minutes);
        let minutes = minutes.or(before.map(|before| before.minutes));
        let minutes = minutes.or(written.map(|_| MINUTES));
        match (machines, minutes) {
            (Some(machines), Some(minutes)) => Ok(Self { machines, minutes }),
            (takes, minutes) => {
                let missing = [
                    takes
                        .is_none()
                        .then_some("`--takes`（占机器上的什么：svc-a:shared,svc-b，或整台 all）"),
                    minutes
                        .is_none()
                        .then_some("`--minutes`（一个测试最多跑几分钟）"),
                ];
                Err(missing.into_iter().flatten().collect::<Vec<_>>().join("、"))
            }
        }
    }

    /// What tests need that run together, one after the other, on the same machines; None: they need
    /// different numbers of machines. Example: [x86, 20 min] and [ui, 10 min] -> [ui,x86], 30 min.
    pub fn together<'a>(mut all: impl Iterator<Item = &'a Said>) -> Option<Self> {
        let first = all.next()?.clone();
        all.try_fold(first, |mut sum, one| {
            if sum.machines.len() != one.machines.len() {
                return None;
            }
            for (sum, one) in sum.machines.iter_mut().zip(&one.machines) {
                sum.is = both(&sum.is, &one.is);
                sum.takes = super::queue::both(&sum.takes, &one.takes);
            }
            sum.minutes += one.minutes;
            Some(sum)
        })
    }
}

impl super::Ledger {
    /// Remember what a test of a repository needs, for the next time it runs.
    /// Example: ("svc", "tasks", one x86 machine, 20 minutes).
    pub fn say(&mut self, repo: &std::path::Path, test: &str, said: Said) {
        let repo = self.said.entry(repo.to_owned()).or_default();
        repo.insert(test.to_owned(), said);
    }

    /// What was said of a test last; None: it was never handed in.
    pub fn said(&self, repo: &std::path::Path, test: &str) -> Option<&Said> {
        self.said.get(repo)?.get(test)
    }
}

/// Whether a run on `place`, whose machines were asked for as `wanted`, is one on machines that are
/// `asked`. Example: (["any"], "lab2", ["x86"]) and (["lab2"], "lab2", ["x86"]) -> true;
/// (["ui"], "lab2", ["x86"]) and (["any", "any"], "lab2", ["x86"]) -> false.
pub fn is_at(asked: &[String], place: &str, wanted: &[String]) -> bool {
    let names: Vec<&str> = machines_of(place).collect();
    names.len() == asked.len()
        && asked.iter().zip(names).enumerate().all(|(at, (is, name))| {
            let known = wanted.get(at).map_or("", String::as_str);
            words(is)
                .all(|word| word == ANY || word == name || words(known).any(|known| known == word))
        })
}

/// The places that do for `job`, each one machine for each it wants, none twice; those with the fewest other tags
/// come first, so that the rare machine stays free for who needs it. Where its tests are built for some machines only, the one
/// under test is one of these. Err: there is none, or a K named a machine without a reason.
/// Example: lab1 [x86, ui], lab2 [x86], lab3 []: [x86] -> [lab2, lab1]; [x86, any] -> [lab2+lab3,
/// lab1+lab3, …]; [gpu] -> Err("没有机器是「gpu」：…").
pub fn places_for(job: &Job, machines: &BTreeMap<String, Occupied>) -> Result<Vec<String>, String> {
    if job.machines.is_empty() {
        return Err("没有写要什么机器：重新交一次，写明 `--machine`".into());
    }
    let all_words = || job.machines.iter().flat_map(|want| words(&want.is));
    let does = |word: &str, name: &str, machine: &Occupied| {
        word == ANY || word == name || machine.tags.iter().any(|tag| tag == word)
    };
    if let Some(word) = all_words().find(|word| {
        let mut all = machines.iter();
        !all.any(|(name, machine)| does(word, name, machine))
    }) {
        return Err(format!("没有机器是「{word}」。{}", registered(machines)));
    }
    let named = all_words().find(|word| machines.contains_key(*word));
    if let (Some(name), Some(_), Work::Tests(_), None) = (named, &job.k, &job.work, &job.only) {
        return Err(format!(
            "写死了机器「{name}」：别的机器空着也轮不到它。写它要什么样的机器，随便哪台都行就写 `any`；真的只能在这台上跑，加 `--why` 说明原因。{}",
            registered(machines)
        ));
    }
    // Every way to fill them so far, with how many tags its machines have.
    let mut ways: Vec<(Vec<&str>, usize)> = vec![(Vec::new(), 0)];
    for (at, want) in job.machines.iter().enumerate() {
        let fits = machines.iter().filter(|(name, machine)| {
            let built = at > 0 || job.built_for.is_empty() || job.built_for.contains(name);
            built && words(&want.is).all(|word| does(word, name, machine))
        });
        let fits: Vec<(&str, usize)> = fits
            .map(|(name, machine)| (name.as_str(), machine.tags.len()))
            .collect();
        let more = ways.iter().flat_map(|(way, tags)| {
            let free = fits.iter().filter(|(name, _)| !way.contains(name));
            free.map(move |(name, more)| {
                let way = way.iter().chain([name]).copied().collect();
                (way, tags + more)
            })
        });
        ways = more.collect();
    }
    ways.sort_by_key(|(_, tags)| *tags);
    if ways.is_empty() {
        let built = match job.built_for.is_empty() {
            true => String::new(),
            false => format!("（编好的只能在 {} 上跑）", job.built_for.join("、")),
        };
        return Err(format!(
            "凑不齐「{}」{built}。{}",
            job.wanted(),
            registered(machines)
        ));
    }
    let places = ways.into_iter();
    Ok(places.map(|(way, _)| place_of(&way)).collect())
}

/// What machines there are, for a K that asked for one that is not there.
/// Example: lab1 [x86] and lab3 [] -> "登记的是 lab1（x86）、lab3（没有标）。…".
fn registered(machines: &BTreeMap<String, Occupied>) -> String {
    if machines.is_empty() {
        return "一台测试机都没有登记。".into();
    }
    let all = machines
        .iter()
        .map(|(name, one)| match one.tags.is_empty() {
            true => format!("{name}（没有标）"),
            false => format!("{name}（{}）", one.tags.join("、")),
        });
    format!(
        "登记的是 {}。写错了就改；机器少了标，告诉 M，由主对话在机器清单里给它加 tags。",
        all.collect::<Vec<_>>().join("、")
    )
}
