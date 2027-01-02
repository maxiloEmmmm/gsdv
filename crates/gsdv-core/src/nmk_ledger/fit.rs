//! Which machines do for a job. A test says what it needs (`needs`), a machine what it is (`tags`), in
//! words of the project's own that gsdv only compares; `any` stands for every machine that has them all.
use super::queue::{BOTH, Occupied, machines_of};
use std::collections::BTreeMap;

/// The word for a machine that has what the tests need, e.g. `--machine any`; two at once: "any+any".
pub const ANY: &str = "any";

/// Whether a place leaves the machine open. Example: "any" and "lab1+any" -> true; "lab1" -> false.
pub fn is_open(place: &str) -> bool {
    machines_of(place).any(|name| name == ANY)
}

/// Whether a run on `ran` is one on `place`. Example: ("any", "lab2") and ("any+any", "lab1+lab2") ->
/// true; ("any", "lab1+lab2") and ("lab1", "lab2") -> false.
pub fn is_at(place: &str, ran: &str) -> bool {
    let same = |(wanted, name): (&str, &str)| wanted == ANY || wanted == name;
    machines_of(place).count() == machines_of(ran).count()
        && machines_of(place).zip(machines_of(ran)).all(same)
}

/// A job's places with each `any` replaced by every machine that has all of `needs`; among those the
/// ones with the fewest other tags come first, so that the rare machine stays free for who needs it. A
/// place that names an unknown machine is left out. Err: none is left, with what there is.
/// Example: lab1 [x86, ui], lab2 [x86], lab3 []: ("any", [x86]) -> [lab2, lab1]; ("any+any", [x86]) ->
/// [lab1+lab2, lab2+lab1]; ("any", [gpu]) -> Err("没有机器有「gpu」：…").
pub fn places_for(
    places: &[String],
    needs: &[String],
    machines: &BTreeMap<String, Occupied>,
) -> Result<Vec<String>, String> {
    let fit = |machine: &Occupied| needs.iter().all(|need| machine.tags.contains(need));
    let mut fitting: Vec<(&str, usize)> = machines
        .iter()
        .filter(|(_, machine)| fit(machine))
        .map(|(name, machine)| (name.as_str(), machine.tags.len()))
        .collect();
    fitting.sort_by_key(|(_, tags)| *tags);
    let mut found: Vec<String> = Vec::new();
    for place in places {
        // Every way to fill it in so far, with how many tags its machines have.
        let mut ways: Vec<(Vec<&str>, usize)> = vec![(Vec::new(), 0)];
        for name in machines_of(place) {
            let choice: Vec<(&str, usize)> = match name {
                ANY => fitting.clone(),
                _ if machines.contains_key(name) => vec![(name, 0)],
                _ => Vec::new(),
            };
            let more = ways.iter().flat_map(|(way, tags)| {
                // A machine named in the place is not also one of its `any`.
                let free = |one: &&(&str, usize)| {
                    !way.contains(&one.0)
                        && (name != ANY || machines_of(place).all(|named| named != one.0))
                };
                let choice = choice.iter().filter(free);
                choice.map(move |(one, more)| {
                    let way = way.iter().chain([one]).copied().collect::<Vec<_>>();
                    (way, tags + more)
                })
            });
            ways = more.collect();
        }
        ways.sort_by_key(|(_, tags)| *tags);
        for (way, _) in ways {
            let place = way.join(&BOTH.to_string());
            if !found.contains(&place) {
                found.push(place);
            }
        }
    }
    match found.is_empty() {
        true => Err(none(places, needs, &fitting, machines)),
        false => Ok(found),
    }
}

/// Why no place is left and what to do about it.
fn none(
    places: &[String],
    needs: &[String],
    fitting: &[(&str, usize)],
    machines: &BTreeMap<String, Occupied>,
) -> String {
    let wanted = places.join("、");
    if machines.is_empty() {
        return format!("没有测试机 {wanted}：一台都没有登记");
    }
    if !places.iter().any(|place| is_open(place)) {
        let names: Vec<&str> = machines.keys().map(String::as_str).collect();
        return format!("没有测试机 {wanted}：有 {}", names.join("、"));
    }
    let all = machines
        .iter()
        .map(|(name, one)| match one.tags.is_empty() {
            true => format!("{name}（没有标）"),
            false => format!("{name}（{}）", one.tags.join("、")),
        });
    let all = all.collect::<Vec<_>>().join("、");
    let needs = needs.join("、");
    let what = match fitting {
        [] => format!("没有机器同时有「{needs}」"),
        _ => format!("{wanted} 凑不齐：有「{needs}」的只有 {} 台", fitting.len()),
    };
    format!(
        "{what}。登记的是 {all}。测试的 needs 写错了就改；几个测试要的不一样就分开交；机器少了标，告诉 M，由主对话在机器清单里给它加 tags；只能在某一台上跑就写机器名，加 --why 说明原因"
    )
}
