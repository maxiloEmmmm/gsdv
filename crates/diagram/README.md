# diagram

前端无关的图模型与布局：前端（`crates/mermaid`、`crates/g6`）产出 `Parsed`，这里排成 vizshape 几何 IR，
后端（`termdiagram` / `eguidiagram`）只画 IR。

```text
Parsed ──layout(&dyn LayoutMetrics, &LayoutOptions)──▶ vizshape::geom::Geometry
```

| 模块 | 内容 |
|---|---|
| `flowchart` | 模型（节点、边、子图、样式）与布局：`graphlayout::layered` 分层 + 复合子图，这里放标签、子图标题、正交走线 |
| `sequence` | 模型与布局（按列 / 按事件，不是图布局）、布局自检 |
| `metrics` | `LayoutMetrics`（文字度量 + 间距 + 形状尺寸）、`CellLayout`（字符格）、`PixelMetrics`（像素，mermaid 默认配置）、`Measured`（换文字度量）、`WithSpacing` |
| `text` | 标签标记（实体、`<br>`、HTML 标签、Markdown 字符串）→ `Label`，按宽度折行（`Wrap`） |
| `network` | 节点-边图（G6）：模型、布局胶水、边路径、标签；静态插件（`plugins`：标题、图例在内容四周，hull 轮廓是 `Prim::Polygon`） |
| `config` / `diag` / `check` | 解释过的配置、诊断与不可信输入上限、布局自检 |
| `markdown` | Markdown 里某种语言的围栏块（`fenced_blocks(md, "mermaid" / "g6")`） |
| `validate`（feature `term`） | 围栏块检查（解析 → 终端排版 → 自检），mermaid 与 g6 的 `validate` 共用 |
| `term`（feature） | `TermDiagram`：按宽度依次尝试舒展 → 紧凑 → 标签折行 24 / 16 / 10 列，取第一个放得下的，`termdiagram` 画 |
| `egui`（feature） | `layout`：egui 字形测量 + `PixelMetrics` 间距，边端点裁到形状轮廓（`eguidiagram::outline`） |

`geom` / `style` 是 vizshape 的再导出。

```sh
cd crates/diagram
cargo test --features term,egui
cargo test --release --features term --test perf_gates -- --nocapture
```

| 场景（release） | 布局耗时 |
|---|---|
| 200 节点 flowchart（子图、标签、长边、回边），字符格 | ≈ 13 ms |
| 200 节点 / 20 个子图、大量跨子图边的复合图 | ≈ 32 ms |
| 同上，像素度量 | ≈ 12 ms |
| 300 条消息 sequenceDiagram（片段、便签、自动编号），字符格 / 像素 | ≈ 0.7 ms / 0.8 ms |

上限（50 ms）固化在 `tests/perf_gates.rs`。MIT OR Apache-2.0。
