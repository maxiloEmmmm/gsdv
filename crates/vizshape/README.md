# vizshape

与后端无关的可视化图元层，只依赖 std。布局（`diagram`，以后的图表组件与 G2 图表）输出它，后端
（`termdiagram` 字符格、`eguidiagram` 矢量）只画它。

| 模块 | 内容 |
|---|---|
| `geom` | `Geometry`：`Prim::Shape`（`ShapeKind` / `Symbol` 形状框）、`Prim::Path`（折线、线型、箭头 `Marker`、曲线 `Curve`）、`Prim::Text`（`Label`、对齐、字号、转角）、`Prim::Polygon`（闭合多边形，hull）、`Role`；`Point` / `Rect` |
| `metrics` | `Metrics`：后端实现的文字度量（`text_width`、`line_height`、`grid`），默认的 `label_size` / `snap` |
| `style` | `Rgb`、CSS 颜色解析、`Dash`、`StyleProps`（fill / stroke / color / stroke-width / dasharray / font-weight） |
| `text` | `Label` / `Span`：按行、按样式分段的文字 |
| `curve` | `flatten`：边曲线（basis / step / Catmull-Rom / 圆角 / 贝塞尔）展平成折线，`f64` 移植 eguidiagram 的采样（f32 精度内一致） |
| `motion` | 动画配置 IR：`Ease`（G 的全部缓动名与 `cubic-bezier`，算法照 G）、`Effect` / `Fields` / `Part` / `Stage`、`Motion::g6_default` / `mermaid_default`、`Effect::named`（G6 命名动画）、`Fields::from_g6`；`Flow` / `Pulse` 循环动效 |
| `tween` | 过渡：`tween(from, to, cause, opts)` 按元素 id（无 keys 按 Role）配对，规范化成结构相同的一对几何 + 每图元 `Track`（GPU 按实例下标配对插值）；`frame_into`（CPU / 终端逐帧，稳态不分配）、`snapshot`（打断后的起点）、`same_structure` |

坐标约定（半开矩形、字符格中心 `k + 0.5`）见 `geom` 的模块文档。

MIT OR Apache-2.0。
