# vizshape

与后端无关的可视化图元层，只依赖 std。布局（`diagram`，以后的图表组件与 G2 图表）输出它，后端
（`termdiagram` 字符格、`eguidiagram` 矢量）只画它。

| 模块 | 内容 |
|---|---|
| `geom` | `Geometry`：`Prim::Shape`（`ShapeKind` / `Symbol` 形状框）、`Prim::Path`（折线、线型、箭头 `Marker`、曲线 `Curve`）、`Prim::Text`（`Label`、对齐、字号、转角）、`Prim::Polygon`（闭合多边形，hull）、`Role`；`Point` / `Rect` |
| `metrics` | `Metrics`：后端实现的文字度量（`text_width`、`line_height`、`grid`），默认的 `label_size` / `snap` |
| `style` | `Rgb`、CSS 颜色解析、`Dash`、`StyleProps`（fill / stroke / color / stroke-width / dasharray / font-weight） |
| `text` | `Label` / `Span`：按行、按样式分段的文字 |

坐标约定（半开矩形、字符格中心 `k + 0.5`）见 `geom` 的模块文档。

MIT OR Apache-2.0。
