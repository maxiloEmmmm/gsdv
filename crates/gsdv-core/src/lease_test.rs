use super::*;

/// Two registered machines, lab1 with a usage note.
fn machines() -> Machines {
    serde_json::from_value(json!({
        "lab1": {"address": "10.0.0.1", "usage": "svc-a 联调"},
        "lab2": {"address": "10.0.0.2"}
    }))
    .unwrap()
}

/// An info with its holder and one free-form field.
fn info(holder: &str) -> Map<String, Value> {
    json!({"holder": holder, "change": "c1"})
        .as_object()
        .unwrap()
        .clone()
}

#[test]
fn acquire_release_take_follow_the_current_holder() {
    let machines = machines();
    let mut leases = Leases::default();
    let whole = whole_machine;
    let unknown = leases
        .acquire(&machines, "lab9", whole(), info("w/k1"))
        .unwrap_err();
    assert!(unknown.contains("lab1, lab2"), "{unknown}");
    assert!(
        leases
            .acquire(&machines, "lab1", whole(), info("w/k1"))
            .unwrap()
            .1
    );
    let held = leases
        .acquire(&machines, "lab1", whole(), info("w/k2"))
        .unwrap_err();
    assert!(
        held.contains("held by w/k1") && held.contains("\"change\":\"c1\""),
        "{held}"
    );
    assert!(leases.release("lab1", "w/k2", None).is_err());
    assert!(
        leases
            .take(&machines, "lab1", "w/k3", None, info("w/k2"))
            .is_err()
    );
    let (reply, _) = leases
        .take(&machines, "lab1", "w/k1", None, info("w/k2"))
        .unwrap();
    assert_eq!(reply["lease"]["taken_from"], "w/k1");
    let listed = leases.list(&machines);
    assert_eq!(listed["machines"][0]["usage"], "svc-a 联调");
    assert!(listed["machines"][1].get("usage").is_none());
    assert_eq!(listed["machines"][1]["leases"], json!([]));
    assert!(leases.release("lab1", "w/k2", None).unwrap().1);
    assert!(leases.0.is_empty());
}
