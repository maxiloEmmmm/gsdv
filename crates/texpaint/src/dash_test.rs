use super::*;

/// The dashes of `segs` as (start arc length, end arc length) along the
/// subpath, dots as zero-length pairs; arc lengths measured on the pieces.
fn dashes(segs: &[Seg], array: &[f32], phase: f32) -> Vec<(f64, f64)> {
    let dash = Dash {
        array: array.to_vec(),
        phase,
    };
    let pat = Pattern::new(&dash).expect("a pattern");
    let mut out = Vec::new();
    let mut scratch = Scratch::default();
    // Arc length of a point on `segs` (lines only, for these tests).
    let at = |p: V2| {
        let mut acc = 0.0;
        for s in segs {
            let (a, b) = (s.start(), s.end());
            let u = b - a;
            let t = (p - a).dot(u) / u.dot(u);
            if (0.0..=1.0).contains(&t) && ((a + u * t) - p).len() < 1e-9 {
                return acc + t * u.len();
            }
            acc += u.len();
        }
        panic!("point off the path");
    };
    let ok = split(segs, &pat, 1e-3, &mut scratch, |piece| match piece {
        Piece::Run(r) => out.push((at(r[0].start()), at(r.last().unwrap().end()))),
        Piece::Dot(p, _) => out.push((at(p), at(p))),
    });
    assert!(ok);
    out
}

fn line(x0: f64, x1: f64) -> Seg {
    Seg::Line(V2::new(x0, 0.0), V2::new(x1, 0.0))
}

fn close(a: &[(f64, f64)], b: &[(f64, f64)]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| (x.0 - y.0).abs() < 1e-9 && (x.1 - y.1).abs() < 1e-9)
}

#[test]
fn even_pattern_with_phase() {
    let got = dashes(&[line(0.0, 20.0)], &[7.0, 3.0], 2.0);
    let want = [(0.0, 5.0), (8.0, 15.0), (18.0, 20.0)];
    assert!(close(&got, &want), "{got:?}");
}

#[test]
fn odd_pattern_repeats_with_on_and_off_swapped() {
    // [2 1 3] = on 2, off 1, on 3, off 2, on 1, off 3.
    let got = dashes(&[line(0.0, 12.0)], &[2.0, 1.0, 3.0], 0.0);
    let want = [(0.0, 2.0), (3.0, 6.0), (8.0, 9.0)];
    assert!(close(&got, &want), "{got:?}");
}

#[test]
fn zero_length_dashes_are_dots() {
    let got = dashes(&[line(0.0, 10.0)], &[0.0, 4.0], 0.0);
    let want = [(0.0, 0.0), (4.0, 4.0), (8.0, 8.0)];
    assert!(close(&got, &want), "{got:?}");
}

#[test]
fn phase_at_an_entry_end_starts_the_next_entry() {
    let got = dashes(&[line(0.0, 10.0)], &[3.0, 2.0], 3.0);
    let want = [(2.0, 5.0), (7.0, 10.0)];
    assert!(close(&got, &want), "{got:?}");
    let negative = dashes(&[line(0.0, 10.0)], &[3.0, 2.0], -2.0);
    assert!(close(&negative, &got), "{negative:?}");
}

#[test]
fn dashes_continue_across_segments() {
    let segs = [
        line(0.0, 4.0),
        Seg::Line(V2::new(4.0, 0.0), V2::new(4.0, 6.0)),
    ];
    let dash = Dash {
        array: vec![6.0, 2.0],
        phase: 0.0,
    };
    let pat = Pattern::new(&dash).unwrap();
    let mut runs = Vec::new();
    split(&segs, &pat, 1e-3, &mut Scratch::default(), |p| {
        if let Piece::Run(r) = p {
            runs.push(r.to_vec());
        }
    });
    // One dash over the corner (two segments), then 8..10 on the second.
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].len(), 2);
    assert!((runs[0][1].end() - V2::new(4.0, 2.0)).len() < 1e-12);
    assert!((runs[1][0].start() - V2::new(4.0, 4.0)).len() < 1e-12);
}

#[test]
fn curve_dashes_cut_at_arc_length() {
    // A quarter circle of radius 10 (cubic within 2.7e-3 of it).
    let k = 5.522_847_498_307_934;
    let seg = Seg::Cubic(
        V2::new(10.0, 0.0),
        V2::new(10.0, k),
        V2::new(k, 10.0),
        V2::new(0.0, 10.0),
    );
    let dash = Dash {
        array: vec![2.0, 1.0],
        phase: 0.0,
    };
    let pat = Pattern::new(&dash).unwrap();
    let mut lens = Vec::new();
    split(&[seg], &pat, 1e-3, &mut Scratch::default(), |p| {
        if let Piece::Run(r) = p {
            lens.push(r.iter().map(|s| s.length_between(0.0, 1.0)).sum::<f64>());
        }
    });
    let total = seg.length_between(0.0, 0.5) + seg.length_between(0.5, 1.0);
    let whole = (total / 3.0).floor() as usize;
    assert!(lens.len() == whole || lens.len() == whole + 1);
    for l in &lens[..whole] {
        assert!((l - 2.0).abs() < 1e-6, "{l}");
    }
}

#[test]
fn invalid_patterns_are_solid() {
    for (array, phase) in [
        (vec![], 0.0),
        (vec![0.0, 0.0], 0.0),
        (vec![1.0, -1.0], 0.0),
        (vec![f32::NAN], 0.0),
        (vec![1.0], f32::INFINITY),
    ] {
        assert!(Pattern::new(&Dash { array, phase }).is_none());
    }
}

#[test]
fn absurdly_dense_patterns_give_up() {
    let dash = Dash {
        array: vec![1e-4, 1e-4],
        phase: 0.0,
    };
    let pat = Pattern::new(&dash).unwrap();
    let ok = split(
        &[line(0.0, 1e3)],
        &pat,
        1e-3,
        &mut Scratch::default(),
        |_| panic!("no piece expected"),
    );
    assert!(!ok);
}
