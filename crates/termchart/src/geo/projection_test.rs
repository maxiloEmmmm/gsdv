//! 投影数学对照 d3-geo 3.1 / d3-geo-projection 4.0 的输出（默认缩放 / 平移，node 里算出）。

use super::*;
use crate::geo::feature::graticule10;
use crate::geo::stream::bounds;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * b.abs().max(1.0)
}

fn assert_point(name: &str, got: Option<P2>, want: [f64; 2]) {
    let got = got.unwrap_or_else(|| panic!("{name}: 点不可见"));
    assert!(
        close(got[0], want[0]) && close(got[1], want[1]),
        "{name}: {got:?} != {want:?}"
    );
}

const POINTS: [[f64; 2]; 4] = [[0.0, 0.0], [-122.4, 37.8], [139.7, 35.7], [-150.0, -60.0]];

#[test]
fn projections_match_d3_reference_points() {
    let cases: [(&str, [[f64; 2]; 4]); 13] = [
        (
            "equirectangular",
            [
                [480.0, 250.0],
                [153.9391250321611, 149.30472978934387],
                [852.1462764134566, 154.89891146771365],
                [80.4155944021582, 409.8337622391367],
            ],
        ),
        (
            "mercator",
            [
                [480.0, 250.0],
                [153.25999999999993, 140.86183723542047],
                [852.9213888888889, 147.8589923241484],
                [79.58333333333331, 451.4259451330512],
            ],
        ),
        (
            "naturalEarth1",
            [
                [480.0, 250.0],
                [176.41106776818305, 133.07180832702085],
                [829.3692553042063, 139.56614140806997],
                [152.77879038590436, 433.10794463557295],
            ],
        ),
        (
            "equalEarth",
            [
                [480.0, 250.0],
                [187.13048961466444, 119.65535332657183],
                [818.277196726335, 126.33755871923442],
                [178.97016083833142, 442.80119941645137],
            ],
        ),
        (
            "orthographic",
            [
                [480.0, 250.0],
                [313.5460893651657, 97.07969011358239],
                [611.0492076629557, 104.40646776664866],
                [417.625, 466.07333824421744],
            ],
        ),
        (
            "albers",
            [
                [2235.9363494308823, -24.594281642375563],
                [107.8293996861774, 213.76568215360805],
                [-890.6574557084434, -750.508032930886],
                [-989.4899996409893, 1193.6504902173106],
            ],
        ),
        (
            "conicEqualArea",
            [
                [480.0, 350.0557528492503],
                [283.6402014282821, 139.08306621280562],
                [699.6965929962263, 115.45888506490752],
                [49.828135290648106, 192.15161469783715],
            ],
        ),
        (
            "polyconic",
            [
                [480.0, 250.0],
                [350.804336843536, 82.38831454004156],
                [622.7914152581559, 62.27949446124495],
                [434.0537225074812, 456.95283424381387],
            ],
        ),
        (
            "rectangularPolyconic",
            [
                [480.0, 250.0],
                [324.9593686049825, 61.93226652007664],
                [652.506741436528, 45.520518593468836],
                [404.8349406640397, 472.6169872028816],
            ],
        ),
        (
            "stereographic",
            [
                [480.0, 250.0],
                [190.7466147142934, -15.735524896276502],
                [824.9677258315019, -133.2535167972024],
                [369.7682537005985, 631.853970395212],
            ],
        ),
        (
            "conicConformal",
            [
                [480.0, 250.0],
                [326.9044167539854, 84.5589863831139],
                [647.807369066884, 61.968857466659614],
                [14.228820636005025, 125.19698863172603],
            ],
        ),
        (
            "conicEquidistant",
            [
                [480.0, 281.90710565657946],
                [319.66609155067266, 105.69612354535721],
                [657.2336923640705, 83.54096226360656],
                [88.98754902291, 137.1418536725289],
            ],
        ),
        (
            "azimuthalEqualArea",
            [
                [480.0, 250.0],
                [324.99828641127874, 107.60076176935056],
                [630.1954254383786, 83.13533210284444],
                [421.4254587509457, 452.9081629468019],
            ],
        ),
    ];
    for (name, want) in cases {
        let p = named(name).expect(name);
        for (pt, w) in POINTS.iter().zip(want) {
            assert_point(name, p.project(pt[0], pt[1]), w);
        }
    }
}

#[test]
fn albers_usa_routes_points_to_insets() {
    let p = named("albersUsa").unwrap();
    assert_point(
        "lower48",
        p.project(-122.4, 37.8),
        [107.8293996861774, 213.76568215360805],
    );
    assert_point(
        "alaska",
        p.project(-149.9, 61.2),
        [171.17122462409534, 447.062592258631],
    );
    assert_point(
        "hawaii",
        p.project(-157.8, 21.3),
        [299.4995950411043, 451.1187364729819],
    );
    assert_eq!(p.project(0.0, 0.0), None);
}

#[test]
fn fit_extent_matches_d3() {
    let mut p = named("naturalEarth1").unwrap();
    p.fit_extent([0.0, 0.0, 200.0, 100.0], &[Geometry::Sphere]);
    assert!(close(p.scale(), 35.152090627296424), "{}", p.scale());
    let center = p.project(0.0, 0.0).unwrap();
    assert!(close(center[0], 100.0) && close(center[1], 50.0));
}

#[test]
fn sphere_outline_bounds_match_d3() {
    let ortho = named("orthographic").unwrap();
    let b = bounds(&ortho.path(&Geometry::Sphere)).unwrap();
    for (g, w) in b.iter().zip([230.5, 0.5, 729.5, 499.5]) {
        assert!((g - w).abs() < 1e-6, "{b:?}");
    }
    let eq = named("equirectangular").unwrap();
    let b = bounds(&eq.path(&Geometry::Sphere)).unwrap();
    for (g, w) in b.iter().zip([
        0.4987132825899039,
        10.249356641294952,
        959.50128671741,
        489.750643358705,
    ]) {
        assert!((g - w).abs() < 1e-6, "{b:?}");
    }
}

#[test]
fn polygon_crossing_antimeridian_is_cut_and_rejoined() {
    let eq = named("equirectangular").unwrap();
    let poly = Geometry::Polygon(vec![vec![
        [170.0, 10.0],
        [-170.0, 10.0],
        [-170.0, -10.0],
        [170.0, -10.0],
        [170.0, 10.0],
    ]]);
    let parts = eq.path(&poly);
    // d3：M0.5,222.96L27.14,223.36L27.14,276.64L0.5,277.04Z M959.5,277.04L932.86,276.64L932.86,223.36…Z
    assert_eq!(parts.len(), 2, "{parts:?}");
    assert!(parts.iter().all(|p| p.closed));
    let b0 = bounds(&parts[..1]).unwrap();
    let b1 = bounds(&parts[1..]).unwrap();
    let round = |b: [f64; 4]| b.map(|v| (v * 100.0).round() / 100.0);
    assert_eq!(round(b0), [0.5, 222.96, 27.14, 277.04]);
    assert_eq!(round(b1), [932.86, 222.96, 959.5, 277.04]);
}

#[test]
fn orthographic_clips_lines_at_the_horizon() {
    let ortho = named("orthographic").unwrap();
    let parts = ortho.path(&Geometry::LineString(vec![[0.0, 0.0], [120.0, 0.0]]));
    let b = bounds(&parts).unwrap();
    assert!(
        (b[0] - 480.0).abs() < 1e-6 && (b[2] - 729.5).abs() < 1e-6,
        "{b:?}"
    );
    // 整个在背面的多边形被裁掉（d3 输出 null）；反向环表示补集，得到整个可见半球。
    let ring = vec![
        [170.0, 10.0],
        [-170.0, 10.0],
        [-170.0, -10.0],
        [170.0, -10.0],
        [170.0, 10.0],
    ];
    assert!(
        ortho
            .path(&Geometry::Polygon(vec![ring.clone()]))
            .is_empty()
    );
    let mut reversed = ring;
    reversed.reverse();
    let b = bounds(&ortho.path(&Geometry::Polygon(vec![reversed]))).unwrap();
    assert!(
        (b[3] - 499.5).abs() < 1e-6 && (b[1] - 0.5).abs() < 1e-6,
        "{b:?}"
    );
}

#[test]
fn graticule10_matches_d3() {
    let Geometry::MultiLineString(lines) = graticule10() else {
        panic!("应为 MultiLineString");
    };
    assert_eq!(lines.len(), 53);
    assert_eq!(lines[0].len(), 3);
    assert!(close(lines[0][0][1], -89.999999) && close(lines[0][2][1], 89.999999));
    assert_eq!(lines[4].len(), 145);
}

#[test]
fn projection_name_accepts_g2_and_d3_spellings() {
    assert_eq!(
        projection_name(&Opt::from("albersUsa")).as_deref(),
        Some("albersUsa")
    );
    assert_eq!(
        projection_name(&Opt::from("geoMercator")).as_deref(),
        Some("mercator")
    );
    let expr = Opt::obj().with(
        "expr",
        "parallel1_default(rectangularPolyconicRaw).scale(131.215)",
    );
    assert_eq!(
        projection_name(&expr).as_deref(),
        Some("rectangularPolyconic")
    );
    let expr = Opt::obj().with("expr", "projection(polyconicRaw).scale(103.74)");
    assert_eq!(projection_name(&expr).as_deref(), Some("polyconic"));
    assert_eq!(projection_name(&Opt::from("nope")), None);
}

#[test]
fn rotate_option_moves_the_view_center() {
    let p = Projection::from_opt(
        &Opt::obj()
            .with("type", "orthographic")
            .with("rotate", vec![-100.0, -40.0]),
    );
    // 旋转后 (100°E, 40°N) 落在投影中心。
    assert_point("rotate", p.project(100.0, 40.0), [480.0, 250.0]);
}
