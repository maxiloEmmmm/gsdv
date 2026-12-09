// 交互状态（P7，docs/eguichart-gpu-design.md §3.8、§2.17）：拼在网格、点、线段、矩形、扇形、trail 的 shader 前面。
//
// 每个实例（网格逐顶点）一个字：图元号 + 1（低 24 位，0 = 不属于图元：坐标轴、网格线、图例），bit 24 = 描边轮廓
// （只在状态样式加描边时可见的"幽灵"线段：面积、多边形这类只有填充的图元的 active / selected 描边）。
// 每个图元一条静态记录（外框中心、mark 槽、颜色类）与一个动态状态字节（bit0 active，bit1 selected），每个颜色类一个
// 动态字（bit0 视图有图例高亮，bit1 是高亮的值，bit2 被图例过滤）。UI 线程只写变化的字节；状态样式按 mark 槽查表。
// 解析顺序与 CPU 路径 `paint::elem_state` 相同：选中 > 图例高亮 > 高亮（集合或区域）。

struct StStyle {
    fill_k: f32,
    stroke_k: f32,
    fill: u32,
    stroke: u32,
    width: f32,
    // bit0 填充覆盖，bit1 描边覆盖，bit2 线宽覆盖，bit3 默认描边（黑色、线宽至少 1）。
    flags: u32,
    _a: u32,
    _b: u32,
};

struct StSlot {
    // active、inactive、selected、unselected。
    st: array<StStyle, 4>,
    // 缩放 / 平移（定义域窗口变化在像素空间的仿射）：局部 p' = p * window.xy + window.zw。
    window: vec4<f32>,
    // 绘图区（局部坐标；缩放时裁剪到这里）。
    plot: vec4<f32>,
    view: u32,
    zoom: u32,
    _a: u32,
    _b: u32,
};

struct StElem {
    cx: f32,
    cy: f32,
    // 低 8 位 mark 槽，高 24 位颜色类。
    info: u32,
};

struct StGlobal {
    // bit0 有选中，bit1 有高亮集合，bit2 区域高亮。
    flags: u32,
    region_view: u32,
    // 颜色类的字在 st_dyn 里的起点。
    class_base: u32,
    // 循环动效的时间（秒；图示画家的着色器虚线按它流动，图表为 0）。
    time: f32,
    region: vec4<f32>,
    // 热集合：小的高亮集合（悬停）直接放在这里（图元号 + 1，0 = 空），悬停移动只写这 64 字节。
    hot: array<vec4<u32>, 2>,
};

@group(2) @binding(0) var<storage, read> st_inst: array<u32>;
@group(2) @binding(1) var<storage, read> st_elems: array<StElem>;
@group(2) @binding(2) var<storage, read> st_dyn: array<u32>;
@group(2) @binding(3) var<storage, read> st_slots: array<StSlot>;
@group(2) @binding(4) var<uniform> st_g: StGlobal;

// 解析结果：state 0 普通、1 active、2 inactive、3 selected、4 unselected、5 隐藏（图例过滤）。
struct St {
    state: u32,
    ghost: bool,
    thin: bool,
    zoom: bool,
    // 槽的 zoom == 2（图示拖动）：平移整个元素，字形也跟着动（图表的缩放槽不移动字形）。
    move_all: bool,
    style: StStyle,
    window: vec4<f32>,
    plot: vec4<f32>,
};

fn st_identity() -> StStyle {
    return StStyle(1.0, 1.0, 0u, 0u, 0.0, 0u, 0u, 0u);
}

// 图元是否在热集合里。
fn st_hot(id: u32) -> bool {
    let h0 = st_g.hot[0];
    let h1 = st_g.hot[1];
    return any(h0 == vec4<u32>(id)) || any(h1 == vec4<u32>(id));
}

// 隐藏的图元（图例过滤、覆盖层里不在热集合的图元）整个实例移出裁剪体：不产生片元。
fn st_cull(s: St, p: vec4<f32>) -> vec4<f32> {
    if s.state == 5u {
        return vec4<f32>(0.0, 0.0, 2.0, 1.0);
    }
    return p;
}

fn st_of(index: u32) -> St {
    var out = St(0u, false, false, false, false, st_identity(), vec4<f32>(1.0, 1.0, 0.0, 0.0), vec4<f32>(-1e9, -1e9, 1e9, 1e9));
    // 绘制模式（视图统一变量的 `_pad`）：0 普通（热集合算高亮）；1 层缓存的底图（热集合不算高亮，
    // 只取决于其余状态，悬停移动不用重画整层）；2 覆盖层（只画热集合里的图元，按高亮；其余实例，
    // 包括坐标轴这类不属于图元的实例，都剔除）。
    // `_pad` 的 bit2 是"尺寸随视图缩放"（view.wgsl `size_k`），不属于模式。
    let mode = u32(view._pad + 0.5) & 3u;
    if mode == 2u {
        out.state = 5u;
    }
    if index >= arrayLength(&st_inst) {
        return out;
    }
    let w = st_inst[index];
    out.ghost = (w & 0x1000000u) != 0u;
    out.thin = (w & 0x2000000u) != 0u;
    let id = w & 0xFFFFFFu;
    if id == 0u || id > arrayLength(&st_elems) {
        return out;
    }
    let hot = st_hot(id);
    if mode == 2u {
        if !hot {
            return out;
        }
        out.state = 0u;
    }
    let e = st_elems[id - 1u];
    let slot_i = e.info & 255u;
    if slot_i >= arrayLength(&st_slots) {
        return out;
    }
    let slot = st_slots[slot_i];
    if slot.zoom != 0u {
        out.zoom = true;
        out.move_all = slot.zoom == 2u;
        out.window = slot.window;
        out.plot = slot.plot;
    }
    let cw = st_dyn[st_g.class_base + (e.info >> 8u)];
    if (cw & 4u) != 0u {
        out.state = 5u;
        return out;
    }
    let fb = (st_dyn[(id - 1u) >> 2u] >> (((id - 1u) & 3u) * 8u)) & 255u;
    var s = 0u;
    // 逐元素模式（全局 bit3，图示画家用；图表不设）：G6 里一个元素被选中时别的元素仍可以被悬停激活，
    // 所以不能用"有选中就只看选中"的全局规则。字节 bit2 = 隐藏（拖动 / 折叠中的元素）。
    // 优先级：隐藏 > 选中 > active（字节或热集合）> inactive（有激活集合时其余元素）> unselected（有选中时）。
    if (st_g.flags & 8u) != 0u {
        if (fb & 4u) != 0u {
            out.state = 5u;
            return out;
        }
        if (fb & 2u) != 0u {
            s = 3u;
        } else if (fb & 1u) != 0u || (hot && mode != 1u) {
            s = 1u;
        } else if (st_g.flags & 2u) != 0u {
            s = 2u;
        } else if (st_g.flags & 1u) != 0u {
            s = 4u;
        }
        out.state = s;
        if s != 0u {
            out.style = slot.st[s - 1u];
        }
        return out;
    }
    if (st_g.flags & 1u) != 0u {
        s = select(4u, 3u, (fb & 2u) != 0u);
    } else if (cw & 1u) != 0u {
        s = select(2u, 1u, (cw & 2u) != 0u);
    } else if (st_g.flags & 6u) != 0u {
        var act = (fb & 1u) != 0u || (hot && mode != 1u);
        if (st_g.flags & 4u) != 0u && slot.view == st_g.region_view {
            let r = st_g.region;
            act = act || (e.cx >= r.x && e.cx <= r.z && e.cy >= r.y && e.cy <= r.w);
        }
        s = select(2u, 1u, act);
    }
    out.state = s;
    if s != 0u {
        out.style = slot.st[s - 1u];
    }
    return out;
}

fn st_pack(c: vec4<f32>) -> u32 {
    return pack4x8unorm(clamp(c, vec4<f32>(0.0), vec4<f32>(1.0)));
}

// 填充色（预乘）：覆盖色替换，否则乘透明度。隐藏的图元全透明。
fn st_fill(s: St, c: u32) -> u32 {
    if s.state == 5u {
        return 0u;
    }
    if (s.style.flags & 1u) != 0u {
        return s.style.fill;
    }
    if s.style.fill_k == 1.0 {
        return c;
    }
    return st_pack(unpack_color(c) * s.style.fill_k);
}

// 描边色（预乘）：默认描边是不透明黑色；覆盖色替换；否则乘透明度。描边轮廓只在状态样式加描边时可见。
fn st_stroke(s: St, c: u32) -> u32 {
    if s.state == 5u {
        return 0u;
    }
    let adds = (s.style.flags & 10u) != 0u;
    if s.ghost && !adds {
        return 0u;
    }
    if (s.style.flags & 2u) != 0u {
        return s.style.stroke;
    }
    if (s.style.flags & 8u) != 0u {
        return s.style.stroke;  // 主题的默认状态描边（浅色 #000，深色 #fff）
    }
    if s.style.stroke_k == 1.0 {
        return c;
    }
    return st_pack(unpack_color(c) * s.style.stroke_k);
}

// 描边宽：线宽覆盖；默认描边 / 描边覆盖时至少 1（CPU `apply_state`）。
fn st_width(s: St, w: f32) -> f32 {
    if (s.style.flags & 4u) != 0u {
        return s.style.width;
    }
    if (s.style.flags & 10u) != 0u {
        return max(w, 1.0);
    }
    return w;
}

fn st_pos(s: St, p: vec2<f32>) -> vec2<f32> {
    if s.zoom {
        return p * s.window.xy + s.window.zw;
    }
    return p;
}

// 缩放时裁剪到绘图区（片元的局部坐标）。
fn st_keep(clip: vec4<f32>, frag: vec4<f32>) -> bool {
    let local = (frag.xy / view.ppp - view.translate) / view.scale;
    return local.x >= clip.x && local.x <= clip.z && local.y >= clip.y && local.y <= clip.w;
}
