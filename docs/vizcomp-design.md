# vizcomp 设计：图表 / 图示的共享组件层

状态：第三轮完成。title、tooltip、viewport（第一轮），text、axis 标签、legend 布局、track、crosshair、brush、交互输入（第二轮），
tooltip 内容结构、图例命中、图元分组与焦点顺序、组件排布（place）、终端刻度数与坐标轴预留、终端轨道位置（第三轮）都在 `crates/vizcomp`（建立在 vizshape 之上），termchart 与 eguichart 都依赖它。


## 分层

对照 AntV：G2 与 G6 都建立在 `@antv/component`（坐标轴、图例、tooltip、slider、scrollbar……）与
`@antv/g`（图形树 + 渲染器）之上。这里一一对应：

```text
termchart / eguichart (G2 语法：spec → prepare → layout → 图元)     termdiagram / eguidiagram (流程图、时序图)
        │  数据图元：termchart Canvas / eguichart GPU 场景（性能专用，不动）       │
        └──────────────┬──────────────────────────────────────────────────────┘
                 vizcomp（组件逻辑，只用 std）：title、tooltip、viewport、slider、scrollbar、
                          axis 标签布局、legend、crosshair、它们的交互状态机
                       │ 输出 vizshape 图形
                 vizshape（与后端无关的图形 IR、文字 Metrics trait、通用主题 token）
                       │
     画家：termdiagram（字符格）、eguidiagram（egui）……把 IR 画出来
```

- **vizshape**（另一位 agent 负责）：图形 / 几何 IR（由 termdiagram 的 `geom.rs` 演变）、唯一的文字
  `Metrics` trait（`metrics.rs`）、通用主题 token（`style.rs` 的通用部分）。
- **vizcomp**：组件的布局与状态迁移。输入：数据 + 选项 + `vizshape::Metrics`；输出：布局结果与
  vizshape 图形。不依赖 termchart 的 `Opt` / `Plan`、不依赖 egui。
- **不动的部分**：termchart 的 mark Canvas / 字符光栅、eguichart 的 GPU 数据图元场景。只有组件搬家。

## 数值模型：每个后端用原生类型

组件几何对数值类型泛型（`Scalar`，实现：`i32`、`f32`、`f64`）。

为什么不统一成 `f64`：终端按整数格计算（`bh / 2` 是整数除法、居中是 `x + (w - tw) / 2`），egui 按
`f32` 逐步舍入（`8 + 8 + name + 24 + value` 每一步都舍入到 f32）。统一用 `f64` 计算再转回，会多出
精度或把整数除法变成浮点除法，迁移就做不到字节一致。同一套算法按各后端的原生类型实例化后，结果与
迁移前的手写代码逐位相同。

`Scalar` 只有组件真正需要的运算：`zero`、`from_count`、`half`（整数向零取整）、`max_of`、`min_of`、
`clamp_to`，以及 `+ - *`。

输出到 vizshape 时（矢量 IR 是 `f64`）：`i32` / `f32` 到 `f64` 都是无损转换。之后不再在 `f64` 里做运算
再转回，所以 IR 与布局结果一致。

## Metrics：唯一的文字度量接口

vizshape 定义唯一的 `Metrics` trait，由 termchart（格）、eguichart（egui 像素）和图示后端实现。图表组件
对它的要求：

| 需要 | 原因 | 现有实现 |
|---|---|---|
| `text_width(text, font) -> f64` | 标签省略 / 旋转、图例项宽、tooltip 盒子宽 | 终端：`unicode-width`；egui：galley 宽度（无粗体字族时加 `0.05·size`） |
| `line_height(font) -> f64` | 文字框高度 | 终端：1 格；egui：`ceil(size × line_ratio + line_offset)`（G2 `TextMetrics`，快照用 `G2_NODE`） |
| 数值字号 | 图表字号来自 spec（`labelFontSize: 11` 等） | 已统一：`FontSize` 只有一种表示——像素（`f64` 位模式，见下） |
| `bold` | 标题、tooltip 标题 | 已有 `Font::bold` |
| 默认方法 `ellipsis` / `wrap` | 轴标签 `labelAutoEllipsis`、图形树 `wordWrap` | 默认实现（二分省略、G2 折行）在 vizshape；终端覆盖 `ellipsis`（逐字累加，`max <= 0` 返回空串） |

### 字号：唯一的表示是像素

`vizshape::geom::FontSize` 存像素值的 `f64` 位模式（`FontSize::px(v)` / `.get()`）。档位（正文 / 小字 / 标题）
不再是字号，而是主题的**字号角色** `vizshape::style::FontRoles { normal, small, title }`：布局按角色取像素写进几何，
度量与画家只认像素。

- 为什么是 `f64` 位模式：图表字号来自 spec，egui 按 `f32` 用；图示字号由主题按 em 换算，`diagram` 按 `f64`
  算 `em × 0.86`，egui 按 `f32` 算。`f32` 与 `f64` 都能无损放进 `f64`，取回原样，迁移前后字号逐位相同
  （1/100 px 整数表示不了任意 spec 值，`f32` 位表示不了 `diagram` 的 `f64` 乘积）。位模式可以 `Eq` / `Hash`
  （测量缓存的键），`-0.0` 与 NaN 构造时归一。
- 角色换算按后端的原生类型：`FontRoles::scaled(em)`（`f64`，`diagram::PixelMetrics`）、`FontRoles::scaled_f32(em)`
  （egui 外观 `eguidiagram::Style::fonts`）、字符格 `scaled(1.0)`（格里字号不影响宽度）。两种乘积在多数 em
  下差一个 ulp，所以不能统一成一种。
- 布局通过 `diagram::metrics::LayoutMetrics::fonts()` 拿角色；`Measured` 的角色取自量文字的一方（egui 外观），
  不取 `base`。

后端接入（已实现）：

```rust
// termchart（格）：termchart::metrics::CellText
impl vizshape::Metrics for CellText { fn text_width(&self, t: &str, _: Font) -> f64 { f64::from(width(t)) } … }
// eguichart：包装 text::Measure（egui 字体 + TextMetrics），宽度是 f32，转换成 f64 无损
impl vizshape::Metrics for Measure<'_> { fn text_width(&self, t: &str, f: Font) -> f64 { self.width(t, px(f), f.bold) as f64 } … }
```

组件拿到 `f64` 宽度后，转回后端的 `Scalar`（`as f32` / `as i32`，原值本就是 f32 / 整数，转换是精确的）
再计算。

## 组件 API

每个组件是一个文件，形状相同：选项（纯数据）+ 度量后的输入 → 布局结果（`S` 单位）→ 用
`to_shapes()` 转成 vizshape 图形。交互组件还有一个纯函数状态迁移。

### 第一轮（已移入 `crates/vizcomp`）

**viewport**（`viewport.rs`，`Window = (f64, f64)` 归一化窗口，`None` = 整个定义域）

| 函数 | 作用 | 调用方 |
|---|---|---|
| `zoom_factor(zoom_in)` | 0.8 / 1.25 | 全部缩放 |
| `zoom_about(w, focus, factor)` | 以指针为不动点缩放 | 终端 sliderWheel / wheelZoom，egui wheel zoom |
| `zoom_center(w, factor, min_half, max_half)` | 以中心缩放，半宽夹住 | 控件上的滚轮（min 0.01）、键盘（终端不限，egui 0.01..0.5） |
| `drag_track(w, t, Grab, min_span)` | 拖手柄（Start / End）或平移窗口 | slider / scrollbar（终端 min 0.02、手柄 ±1 格；egui min 0.01、8px） |
| `flip(w)` | 竖向控件 ↔ 定义域方向 | 竖向控件、非转置 y |
| `visible(w, eps)` | 覆盖全部 → `None` | 全部（终端滚轮 / 键盘 eps 0，其余 1e-9） |
| `compose(cur, lo, hi)` | 在当前窗口里取一段 | 框选过滤 |
| `slider_initial(a, b, flip)`、`scrollbar_initial(ratio, value, flip)` | 初始窗口 | `termchart::layout::viewport`（两个后端共用） |

**tooltip**（`tooltip.rs`）：`layout(title_w, row_ws, anchor, Bounds, &BoxStyle, Placement) -> TooltipLayout { x, y, w, h, title_top, row_tops }`。

- `BoxStyle { pad_x, pad_y, line_h, title_gap, max_inner }`：终端 `2 / 1 / 1 / 0 / 画布宽 − 4`，egui `12 / 12 / 20 / 4 / 无`。
- `Placement::Side { right, left }`：放在锚点右侧，放不下就放左侧，竖直方向居中，最后夹在边界内（终端）。
  `Placement::Corner { offset }`：G2 DOM tooltip 的放法，左上角在锚点右下方，右边放不下翻到左侧，底部放不下就上移（egui）。
- 命中哪些图元仍由各后端的命中逻辑给出（`termchart::render::tooltip`、`eguichart::tooltip::content`，依赖 Plan）；
  内容结构 `vizcomp::tooltip::Content { title, items }` 与取最近点的规则在第三轮移进 vizcomp（见下）。

**title**（`title.rs`）：`Align::{parse, name, fraction}`、`line_start(align, x, w, text_w)`（终端按格算行起点）、
`subtitle_top(top, title_h, spacing)`。egui 按锚点排版（`fraction`），终端按起点排版（`line_start`）。两者对同一
`Align` 给出同样的视觉对齐，各自保持原来的舍入方式。

**minimap**：两个后端目前都没有 minimap。eguichart 的 slider 迷你图（`Comp.spark`）是最接近的已有逻辑。
`vizcomp::minimap` 作为新组件，在 viewport + slider 轨道之上实现：输入是轨道矩形、窗口和降采样后的序列，
输出是轨道、迷你图折线、窗口遮罩。它没有迁移前的版本，所以不受逐字节一致的约束。

### 第二轮（已移入 `crates/vizcomp`）

组件只拿量好的数（或经 `vizcomp::text::width` / `line_height` 用 `Metrics` 量），按后端的原生类型算。
每个函数都对应迁移前某个后端里的一段手写代码，参数里保留了两个后端的差异（容差、取整、手感）。

| 模块 | 函数 | 调用方（迁移前的位置） |
|---|---|---|
| `text` | `width::<S>(&dyn Metrics, text, font)`、`line_height` | tooltip 标题 / 行宽、标题行宽、图例项宽、终端横轴标签宽 |
| `axis` | `min_stride` + `show`（按步长隐藏）、`spaced`（终端横轴相邻空一格）、`distinct_rows` / `first_per_row`（终端竖轴同一行只留一个） | 终端 `layout::axis_ticks` / `thin_vertical_ticks` |
| `axis` | `thin_stride`（1-2-5 抽稀）、`label_box`、`hide_stride`（overlap hide）、`rotated_extent`、`overflow`（G2 overflowX）、`overhang`（首尾伸出） | egui `axis.rs` `tick_stride` / `label_box` / `hide_overlap`，`layout.rs` `rotated_extent` / `overflow_check` / `fit_edge_labels` |
| `legend` | `flow(widths, Flow { avail, eps, gap, line, max_rows }) -> [Slot { x, y, row, page }]` | 终端横排图例（`eps 0`、`gap 2`、不分页），egui 横排（`eps 1e-3`、`maxRows` 分页） |
| `legend` | `columns(n, Columns { .. })`、`Justify::{parse, shift}` | egui 竖排分列与分页、egui `justify`、终端行内对齐 |
| `track` | `window_span`、`cell_span`（窗口在轨道上的区间）；`grab_cell` / `grab_px`（按在手柄还是窗口）；`on(window, TrackInput, &TrackFeel) -> Option<Window>` | egui `paint::window_rect`、终端 `draw_widgets`；两个后端的控件状态迁移（终端 `widget_action`，egui `widget_window`） |
| `crosshair` | `segment`（像素线段）、`column` / `rows`（字符格） | egui `tooltip::content`、终端 `render::tooltip` / `draw_tooltip` |
| `brush` | `on(state, Step::{Start, Move, End})`、`span(cur, u, v)` | 两个后端框选的开始 / 拖动 / 松开与过滤窗口 |
| `interact` | `Input`、`Key`（从 termchart 移入，termchart 重新导出）、`toggle(set, value)` | 全部交互；`ChartState::apply` 的图例过滤与选中 |

### 第三轮（B2，已移入 `crates/vizcomp`）

| 模块 | 函数 / 类型 | 两个后端的差异（参数） | 调用方（迁移前的位置） |
|---|---|---|---|
| `tooltip` | `Row<M> { name, value, color }`、`Content<M> { title, items }`（`offer_title`：第一个非空标题胜出）、`nearest` / `nearest_by`（取最近点，`total_cmp`，同距取先出现的） | 标记类型 `M`：终端 `Option<Rgb>`（`termchart::TooltipItem` 是它的别名），egui `Color32`；无效点过滤由调用方给（终端排除 x 为 NaN，egui 排除非有限值） | 终端 `render::tooltip` / `polar_series_tooltip`，egui `tooltip::content` / `paint_overlay` |
| `legend` | `hit(boxes, p, HitRule { pad, inclusive })` | `HitRule::CELL`（一行、`[x, x + w)`、不外扩）、`HitRule::PX`（外扩 2px、闭区间） | 终端 `legend_item_at`，egui `legend::item_at` |
| `select` | `By::{Element, Color, X}`（`highlight()` / `select()` 交互名）、`group`、`Member`（termchart `Element` 实现）、`focus_order`、`step`、`same_column`、`position` | 哪些变体生效留在后端（终端每个开着的都发，egui 按 ByColor > ByX > 自身取第一个）；`FocusOrder::Position`（终端：有内容的图元按位置，到头停住，↑↓ 同列）/ `Index`（egui：全部按序号，绕回） | 终端 / egui `group_keys`、`keyboard` |
| `place` | `units`、`fill`、`thickness`、`stack`、`spread`、`handle_thickness`；`Justify::{parse_group, offset}` | 组内对齐按 egui 原规则（`top` 算靠前、不认识的值靠后、不夹到 0），与图例行内对齐的 `Justify::{parse, shift}` 分开 | egui `group_components` / `compute_padding` / `place_components`、slider 与连续图例的厚度 |
| `legend` | `wrap_extent`、`column_extent`（G2 computeComponentSize 估计分类图例的行 / 列数与长度） | — | egui `legend_category_size` |
| `axis` | `tick_count`、`tick_target`、`side_axis_width`、`side_axis_height`、`parallel_reserve` | 终端每 10 格（横）/ 3 行（竖）一个刻度；egui 只共用 `tickCount` 的换算 | 终端 `layout::tick_target`、`guide::reserve`、右侧坐标轴宽，egui `axis_tick_count` |
| `track` | `first_column`、`Cells::next` | 终端按格排轨道；egui 的轨道是普通组件，走 `place` | 终端 `layout_view` 的控件位置 |

还留在图表库里的（依赖 `Plan` / 图元 / spec 选项，或两个后端的规则本来就不同）：命中本身（终端按命中表
与共享 x 的带宽、egui 按空间索引与系列点；系列项的回退规则也不同）、分派器、各组件读样式的部分
（`compute_component_size` 里按 `CompKind` 读 `tickLength` / `labelSpacing` 等选项再求和、G2 `defaultSize` 表）、
`guide::reserve` 里实例化比例尺量标签宽与连续大小图例的行。

### 图示浏览（新组件，没有迁移前的版本）

给流程图 / 时序图这类比视口大的图用（termdiagram、eguidiagram），设计与验证见 `docs/mermaid-design.md` §14.5。

| 模块 | 函数 / 类型 | 两个后端的差异（参数） |
|---|---|---|
| `pan_zoom` | `View { scale, x, y, mode }`、`Frame { content, viewport, min_scale, max_scale, readable }`、`Nav`、`Action`、`handle(&View, &Frame, Nav) -> Action`、`View::{initial, initial_at, apply, visible, to_screen, to_content}`、`clamp`、`start_point`、`frozen_offset` | egui：`readable = 10pt / 正文字号`、缩放 0.1..4；终端：缩放固定 1（缩放类操作失效），坐标按格取整 |
| `minimap` | `layout(&View, &Frame, &Options) -> Option<Minimap>`、`Minimap::{to_content, contains, shapes}`（底、内容块、可见区域框的 vizshape 图形） | egui 160×120px、按节点 / 参与者矩形画块；终端 24×8 格、按画布非空格采样、可见区域用实心字形 + 底色 |
| `graph` | G6 behaviors 状态机（`docs/g6-design.md` §9.7）：`Behaviors`（drag-canvas / zoom-canvas / scroll-canvas / drag-element[-force] / click-select / hover-activate / collapse-expand / focus-element / brush-select / lasso-select）、`State`（选中、悬停与 active、折叠、按下的手势、拖动、框选区域、键盘光标）、`Event`（已命中、内容坐标）、`handle(&State, &dyn Topology, &Behaviors, Event) -> Vec<Action>`、`State::apply`、`neighborhood`、`Behaviors::canvas`（过滤 `pan_zoom::Nav`） | egui：拖元素、Shift 多选 / 框选、双击折叠；终端：不拖元素，Tab / 空格 / `c` / Esc |
| `graph_index` | `GraphIndex::of(&Geometry, trees)`：从几何推边的两端与 combo 成员、网格命中（节点 > 边 > combo），实现 `graph::Topology` | 坐标单位随几何（GUI 像素、终端格）；命中容差由画家给 |
| `keys_badge` | `LABELS`、`label(focused)`：可交互图（G2 图表、G6 / mermaid 图示）右上角键盘模式徽标的文字。点 / 拖图只交互、不改焦点，键盘模式只经徽标进入 / 退出（Esc、点别处也退出） | egui：egui-kit `helper::keys_badge`（eguichart 与 eguidiagram 共用：徽标点击、Esc、焦点锁、绘制）；终端：gsdv-tui `tui/keys_badge.rs`（按格的位置、点击判定、绘制，两侧补一格内边距） |

## 交互状态机接口

宿主持有状态 `ChartState`，控制器是纯函数 `handle(plan, &state, Input) -> Vec<Action>`，
`state.apply(action) -> bool`（是否改变）。与图表无关的迁移在 vizcomp：

```text
事件 (vizcomp::interact::Input，后端单位)
   │  命中：图表的分派器按布局结果（轨道、图例项、绘图区）找目标
   ▼
组件迁移（vizcomp，纯函数）：track::on（slider / scrollbar）、brush::on / span（框选）、
                              viewport::zoom_*（滚轮 / 键盘）、interact::toggle（图例过滤、选中）
   │
宿主：state.apply(action) → 变了就重新布局 → 画
```

- 分派器（先控件、再图例、再绘图区的图元）留在 termchart / eguichart，因为它要访问 `Plan` 和图元。
- 状态是纯数据（窗口、悬停、锁定、框选起点），归宿主所有；vizcomp 不保存状态。两个后端用同一个迁移函数，
  差异只在参数（`TrackFeel { min_span, min_half, reversed }`、抓手柄的判定 `grab_cell` / `grab_px`）。

## 迁移与验证

每一步都是纯重构，必须验证输出完全一致：termchart 画廊文本（100×30）逐字节一致；eguichart CPU / GPU 画廊 PNG
逐字节一致；交互探针（固定交互脚本逐帧输出文本 / 像素哈希、tooltip 内容、actions）一致；G2 对照分数（CPU、GPU）
不变；`gpu_parity` / `animate` / `interact` 测试与 termchart、termframe、eguichart 的 release 性能关卡全部通过。
