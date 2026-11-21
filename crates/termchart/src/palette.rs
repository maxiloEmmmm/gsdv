//! 调色板：G2 的分类色板（`src/theme/light.ts` tokens、`src/palette`）与 d3-scale-chromatic 常用方案。

use crate::color::{Ramp, Rgb};

fn hex(list: &[&str]) -> Vec<Rgb> {
    list.iter().filter_map(|c| Rgb::parse(c)).collect()
}

/// G2 light 主题的 category10。
pub const G2_CATEGORY10: [&str; 10] = [
    "#1783FF", "#00C9C9", "#F0884D", "#D580FF", "#7863FF", "#60C42D", "#BD8F24", "#FF80CA",
    "#2491B3", "#17C76F",
];

/// G2 light 主题的 category20。
pub const G2_CATEGORY20: [&str; 20] = [
    "#1783FF", "#00C9C9", "#F0884D", "#D580FF", "#7863FF", "#60C42D", "#BD8F24", "#FF80CA",
    "#2491B3", "#17C76F", "#AABA01", "#BC7CFC", "#237CBC", "#2DE379", "#CE8032", "#FF7AF4",
    "#545FD3", "#AFE410", "#D8C608", "#FFA1E0",
];

/// 分类色板（按名字）。
pub fn categorical(name: &str) -> Option<Vec<Rgb>> {
    let list: &[&str] = match name.to_ascii_lowercase().as_str() {
        "category10" => &G2_CATEGORY10,
        "category20" => &G2_CATEGORY20,
        // G2 `src/palette/category10.ts`（经典 AntV 色板）。
        "classic" | "antv" => &[
            "#5B8FF9", "#5AD8A6", "#5D7092", "#F6BD16", "#6F5EF9", "#6DC8EC", "#945FB9", "#FF9845",
            "#1E9493", "#FF99C3",
        ],
        "d3category10" | "schemecategory10" => &[
            "#1f77b4", "#ff7f0e", "#2ca02c", "#d62728", "#9467bd", "#8c564b", "#e377c2", "#7f7f7f",
            "#bcbd22", "#17becf",
        ],
        "tableau10" => &[
            "#4e79a7", "#f28e2c", "#e15759", "#76b7b2", "#59a14f", "#edc949", "#af7aa1", "#ff9da7",
            "#9c755f", "#bab0ab",
        ],
        "set1" => &[
            "#e41a1c", "#377eb8", "#4daf4a", "#984ea3", "#ff7f00", "#ffff33", "#a65628", "#f781bf",
            "#999999",
        ],
        "set2" => &[
            "#66c2a5", "#fc8d62", "#8da0cb", "#e78ac3", "#a6d854", "#ffd92f", "#e5c494", "#b3b3b3",
        ],
        "set3" => &[
            "#8dd3c7", "#ffffb3", "#bebada", "#fb8072", "#80b1d3", "#fdb462", "#b3de69", "#fccde5",
            "#d9d9d9", "#bc80bd", "#ccebc5", "#ffed6f",
        ],
        "pastel1" => &[
            "#fbb4ae", "#b3cde3", "#ccebc5", "#decbe4", "#fed9a6", "#ffffcc", "#e5d8bd", "#fddaec",
            "#f2f2f2",
        ],
        "pastel2" => &[
            "#b3e2cd", "#fdcdac", "#cbd5e8", "#f4cae4", "#e6f5c9", "#fff2ae", "#f1e2cc", "#cccccc",
        ],
        "dark2" => &[
            "#1b9e77", "#d95f02", "#7570b3", "#e7298a", "#66a61e", "#e6ab02", "#a6761d", "#666666",
        ],
        "accent" => &[
            "#7fc97f", "#beaed4", "#fdc086", "#ffff99", "#386cb0", "#f0027f", "#bf5b17", "#666666",
        ],
        "paired" => &[
            "#a6cee3", "#1f78b4", "#b2df8a", "#33a02c", "#fb9a99", "#e31a1c", "#fdbf6f", "#ff7f00",
            "#cab2d6", "#6a3d9a", "#ffff99", "#b15928",
        ],
        _ => return None,
    };
    Some(hex(list))
}

/// 连续色带（sequential / diverging），按名字，大小写不敏感，可带 `interpolate` / `scheme` 前缀。
pub fn ramp(name: &str) -> Option<Ramp> {
    let lower = name.to_ascii_lowercase();
    let key = lower
        .trim_start_matches("interpolate")
        .trim_start_matches("scheme");
    let list: &[&str] = match key {
        "ylgnbu" => &[
            "#ffffd9", "#edf8b1", "#c7e9b4", "#7fcdbb", "#41b6c4", "#1d91c0", "#225ea8", "#253494",
            "#081d58",
        ],
        "ylorrd" => &[
            "#ffffcc", "#ffeda0", "#fed976", "#feb24c", "#fd8d3c", "#fc4e2a", "#e31a1c", "#bd0026",
            "#800026",
        ],
        "ylorbr" => &[
            "#ffffe5", "#fff7bc", "#fee391", "#fec44f", "#fe9929", "#ec7014", "#cc4c02", "#993404",
            "#662506",
        ],
        "ylgn" => &[
            "#ffffe5", "#f7fcb9", "#d9f0a3", "#addd8e", "#78c679", "#41ab5d", "#238443", "#006837",
            "#004529",
        ],
        "orrd" => &[
            "#fff7ec", "#fee8c8", "#fdd49e", "#fdbb84", "#fc8d59", "#ef6548", "#d7301f", "#b30000",
            "#7f0000",
        ],
        "pubu" => &[
            "#fff7fb", "#ece7f2", "#d0d1e6", "#a6bddb", "#74a9cf", "#3690c0", "#0570b0", "#045a8d",
            "#023858",
        ],
        "bugn" => &[
            "#f7fcfd", "#e5f5f9", "#ccece6", "#99d8c9", "#66c2a4", "#41ae76", "#238b45", "#006d2c",
            "#00441b",
        ],
        "gnbu" => &[
            "#f7fcf0", "#e0f3db", "#ccebc5", "#a8ddb5", "#7bccc4", "#4eb3d3", "#2b8cbe", "#0868ac",
            "#084081",
        ],
        "purd" => &[
            "#f7f4f9", "#e7e1ef", "#d4b9da", "#c994c7", "#df65b0", "#e7298a", "#ce1256", "#980043",
            "#67001f",
        ],
        "rdpu" => &[
            "#fff7f3", "#fde0dd", "#fcc5c0", "#fa9fb5", "#f768a1", "#dd3497", "#ae017e", "#7a0177",
            "#49006a",
        ],
        "blues" => &[
            "#f7fbff", "#deebf7", "#c6dbef", "#9ecae1", "#6baed6", "#4292c6", "#2171b5", "#08519c",
            "#08306b",
        ],
        "greens" => &[
            "#f7fcf5", "#e5f5e0", "#c7e9c0", "#a1d99b", "#74c476", "#41ab5d", "#238b45", "#006d2c",
            "#00441b",
        ],
        "reds" => &[
            "#fff5f0", "#fee0d2", "#fcbba1", "#fc9272", "#fb6a4a", "#ef3b2c", "#cb181d", "#a50f15",
            "#67000d",
        ],
        "oranges" => &[
            "#fff5eb", "#fee6ce", "#fdd0a2", "#fdae6b", "#fd8d3c", "#f16913", "#d94801", "#a63603",
            "#7f2704",
        ],
        "purples" => &[
            "#fcfbfd", "#efedf5", "#dadaeb", "#bcbddc", "#9e9ac8", "#807dba", "#6a51a3", "#54278f",
            "#3f007d",
        ],
        "greys" | "grays" => &[
            "#ffffff", "#f0f0f0", "#d9d9d9", "#bdbdbd", "#969696", "#737373", "#525252", "#252525",
            "#000000",
        ],
        "viridis" => &[
            "#440154", "#482878", "#3e4989", "#31688e", "#26828e", "#1f9e89", "#35b779", "#6ece58",
            "#b5de2b", "#fde725",
        ],
        "plasma" => &[
            "#0d0887", "#5302a3", "#8b0aa5", "#b83289", "#db5c68", "#f48849", "#febd2a", "#f0f921",
        ],
        "inferno" => &[
            "#000004", "#320a5e", "#781b6c", "#bb3654", "#ec6824", "#fbb41a", "#fcffa4",
        ],
        "magma" => &[
            "#000004", "#2c115f", "#721f81", "#b73779", "#f1605d", "#feb078", "#fcfdbf",
        ],
        "cividis" => &[
            "#00224e", "#35456c", "#666970", "#948e77", "#c8b866", "#fee838",
        ],
        "turbo" => &[
            "#23171b", "#4a58dd", "#2f9df5", "#27d7c4", "#4df884", "#95fb51", "#dedd32", "#ffa423",
            "#f65f18", "#ba2208", "#900c00",
        ],
        "warm" => &[
            "#6e40aa", "#bf3caf", "#fe4b83", "#ff7847", "#e2b72f", "#aff05b",
        ],
        "cool" => &[
            "#6e40aa", "#4c6edb", "#23abd8", "#1ddfa3", "#52f667", "#aff05b",
        ],
        "rainbow" | "sinebow" => &[
            "#6e40aa", "#ee4395", "#ff8c38", "#c9d33a", "#5ff15e", "#1ddfa3", "#2f96e0", "#6e40aa",
        ],
        "rdbu" => &[
            "#67001f", "#b2182b", "#d6604d", "#f4a582", "#fddbc7", "#f7f7f7", "#d1e5f0", "#92c5de",
            "#4393c3", "#2166ac", "#053061",
        ],
        "rdylbu" => &[
            "#a50026", "#d73027", "#f46d43", "#fdae61", "#fee090", "#ffffbf", "#e0f3f8", "#abd9e9",
            "#74add1", "#4575b4", "#313695",
        ],
        "rdylgn" => &[
            "#a50026", "#d73027", "#f46d43", "#fdae61", "#fee08b", "#ffffbf", "#d9ef8b", "#a6d96a",
            "#66bd63", "#1a9850", "#006837",
        ],
        "spectral" => &[
            "#9e0142", "#d53e4f", "#f46d43", "#fdae61", "#fee08b", "#ffffbf", "#e6f598", "#abdda4",
            "#66c2a5", "#3288bd", "#5e4fa2",
        ],
        "piyg" => &[
            "#8e0152", "#c51b7d", "#de77ae", "#f1b6da", "#fde0ef", "#f7f7f7", "#e6f5d0", "#b8e186",
            "#7fbc41", "#4d9221", "#276419",
        ],
        "brbg" => &[
            "#543005", "#8c510a", "#bf812d", "#dfc27d", "#f6e8c3", "#f5f5f5", "#c7eae5", "#80cdc1",
            "#35978f", "#01665e", "#003c30",
        ],
        "puor" => &[
            "#2d004b", "#542788", "#8073ac", "#b2abd2", "#d8daeb", "#f7f7f7", "#fee0b6", "#fdb863",
            "#e08214", "#b35806", "#7f3b08",
        ],
        "rdgy" => &[
            "#67001f", "#b2182b", "#d6604d", "#f4a582", "#fddbc7", "#ffffff", "#e0e0e0", "#bababa",
            "#878787", "#4d4d4d", "#1a1a1a",
        ],
        _ => return None,
    };
    Some(Ramp::new(hex(list)))
}

/// 由渐变字符串（G2 的 `range: "#fff-#000"`）构造色带。
pub fn gradient(text: &str) -> Option<Ramp> {
    let colors: Vec<Rgb> = text.split('-').filter_map(Rgb::parse).collect();
    (colors.len() >= 2).then(|| Ramp::new(colors))
}
