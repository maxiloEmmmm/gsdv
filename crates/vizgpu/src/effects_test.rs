use super::*;

#[test]
fn shelf_pack_keeps_the_atlas_under_the_area_cap() {
    // 40 块 1000² 的区域（不封顶时约 8000 × 5000，两张图集 ~320 MB）。上限取 eguichart 的
    // `FX_ATLAS_BYTES_MAX`（96 MB）/ 8。
    let sizes = vec![[1000u32, 1000u32]; 40];
    let cap = (96u64 << 20) / 8;
    let (pos, size) = shelf_pack(&sizes, 8192, cap);
    assert!(u64::from(size[0]) * u64::from(size[1]) <= cap, "{size:?}");
    let placed = pos.iter().filter(|p| p.is_some()).count();
    assert!(placed > 0 && placed < 40, "{placed}");
    // 不重叠。
    let rects: Vec<_> = pos.iter().flatten().collect();
    for (i, a) in rects.iter().enumerate() {
        for b in &rects[i + 1..] {
            let overlap_x = a[0] < b[0] + 1000 && b[0] < a[0] + 1000;
            let overlap_y = a[1] < b[1] + 1000 && b[1] < a[1] + 1000;
            assert!(!(overlap_x && overlap_y), "{a:?} {b:?}");
        }
    }
    // 没有面积上限时全部放下（行为与之前相同）。
    let (pos, _) = shelf_pack(&sizes, 8192, u64::MAX);
    assert!(pos.iter().all(Option::is_some));
}
