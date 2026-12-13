# eguidiagram

vizshape 几何 IR 的 egui 后端：真实形状轮廓（菱形、圆柱、六边形……）、曲线边（`basis` 等）、箭头、
mermaid 默认配色，不认识 mermaid 或图模型。依赖 `vizshape` 与 `egui`。

```rust
let geom = eguidiagram::layout::layout(&mermaid::parse(src)?, Some(ui.ctx()), &eguidiagram::Style::mermaid())?;
let tf = eguidiagram::Transform { origin: ui.min_rect().min, scale: 1.0 };
eguidiagram::paint(ui.painter(), &geom, tf, &eguidiagram::Style::mermaid());
```

- `EguiMetrics`：egui 字形测量，实现 `vizshape::metrics::Metrics`（没有上下文时按字号估算）。
- `outline`：`clip_edges` 把边端点从外接矩形裁到形状轮廓上（轮廓定义在 `vizshape::outline`，与 diagram 的 G6 端点共用）。
- `view::show`：只浏览的 CPU 控件（平移、缩放、小地图、冻结表头），动画归宿主持有的 `cpu_anim::CpuAnim`。
- feature `offscreen`：`offscreen::Offscreen` 跑一帧 egui、软件光栅出 PNG；`compare` 打与 mermaid 参考图的
  结构 / 像素分（`examples/compare.rs`，参考图见 `crates/mermaid/tools/mermaid-ref`）。

- feature `gpu`（`docs/g6-design.md` §9）：`gpu` 模块在 vizgpu 上画几何——后台把 CPU 路径的同一份形状编译成 SDF
  点 / 矩形、线段、网格与字形实例（`gpu::compile`），上传一次（`GpuScene`），每帧只写视图统一变量与变了的交互状态；
  `GpuDiagram` 是宿主缓存（后台编译、缩放停下后按新档位重编译、最新者胜），没有设备或还没编译好时走 CPU。
  `gpu::show_response` 是只浏览的控件（gsdv 的 mermaid 块用它）。
- `graph_view::show_graph`：浏览 + G6 交互（`vizcomp::graph` 状态机：拖动画布 / 元素、缩放、单击选中、悬停激活、
  折叠展开、聚焦、框选 / 套索；插件 tooltip、grid-line、watermark、大图缩略贴图）；`interact` 是状态外观（GPU 与 CPU
  共用一份）与 CPU 路径的改色。拖完 / 折叠交给宿主重建（`GraphResponse::actions`）。宿主自己持有交互状态时每帧用
  `GraphView::set_state` 换入；`Options::lock_tab` 让有焦点的图拿到 Tab / Shift+Tab（`show_graph` 打开）。
- 动画（`docs/vizgpu-design.md` 第三轮）：几何带 `motion` 时，宿主换几何（`Arc` 不同）就按原因过渡
  （`motion::Animator`：默认 `Cause::Data`，宿主可 `GpuDiagram::set_cause` / `GraphView::set_cause`；控件自己在拖动松开时设
  `Layout` 并把被拖的元素保持在落点直到重排的几何到达，折叠 / 展开设 `Collapse` / `Expand`）。tween、两份结构稳定的编译
  （`gpu::anim`，按实例下标配对，对不上的图元交叉淡化）、目标的静止场景都在后台建；过渡帧只写时间 + 派发 vizgpu
  `anim_mix`。边流动（`Geometry::flows`）是着色器虚线，每帧只写时间；节点呼吸 / 涟漪（`pulses`）是循环插值的环。
  CPU 路径（`motion::paint_frame`）用 `Tween::frame_into` + 透明度、按相位切虚线、画环；没有 GPU 时 `cpu_anim::CpuAnim`
  持有时间线（`view::show`、`graph_view`），GPU 场景没就绪时的帧也走 `paint_frame`，所以有没有 GPU 过渡都一样播。
  `gpu::show_response`、`CpuAnim::next_wake` 与 `GraphResponse::next_frame` 给出下一帧的唤醒时间（闲时 `None`）；`Options::visible = false` 时循环不推进、不约下一帧。

```sh
cd crates/eguidiagram
cargo test --features offscreen
# GPU / CPU 对照（mermaid 与 G6 语料）、交互探针、GPU 关卡（单独跑）
cargo run --release --features gpu,offscreen --example gpu_parity            # 加 --anim N：过渡 / 流动的对照
cargo run --release --features gpu,offscreen --example graph_probe           # anim-* 场景：过渡、拖动松开、流动
cargo test --release --features gpu --test gpu_perf_gates -- --nocapture
cargo run --release --features offscreen --example compare -- --corpus <dir> --refs <dir> --out /tmp/compare
```

MIT OR Apache-2.0。
