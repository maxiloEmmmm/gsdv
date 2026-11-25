# termdiagram

Mermaid 子集（`flowchart` / `graph` 与 `sequenceDiagram`）的解析、布局与终端渲染。解析器、分层布局、
正交走线、字符格光栅化全部自己实现，不依赖任何图表 / 布局 / 渲染库（核心只依赖 `unicode-width`）。

布局输出与后端无关的几何 IR（[`geom::Geometry`]：形状框、折线、文字块），终端后端把它画成字符格，
GUI 后端（phase 2）可以用同一份 IR 画矢量图形。设计见仓库 `docs/mermaid-design.md`。

## 快速上手

```rust
use termdiagram::TermDiagram;

let mut d = TermDiagram::new("flowchart LR\n  A[Start] --> B{OK?}\n  B -->|yes| C([Done])")?;
for w in d.warnings() {
    eprintln!("{w}");                       // 不支持的写法：带行列与改法建议
}
let r = d.render(80)?;                      // 解析一次，按宽度缓存各档布局
print!("{}", r.grid.to_ansi());             // 或 to_plain()；r.fits / r.needed_width 告诉宿主是否要横向滚动
```

```text
┌───────┐       ╱───╲        ╭────────╮
│ Start ├─────▶< OK? >─ yes ▶(  Done  )
└───────┘       ╲───╱        ╰────────╯
```

GUI 后端是兄弟 crate `crates/eguidiagram`（egui 矢量绘制、曲线边、mermaid 默认配色，feature `offscreen`
出 PNG）。直接用像素度量排版也可以（`outline` 模块给出每种形状的真实轮廓，`outline::clip_edges`
把边端点裁到轮廓上）：

```rust
let parsed = termdiagram::parse(src)?;
let geom = termdiagram::layout(&parsed, &my_pixel_metrics, &termdiagram::LayoutOptions::default())?;
for prim in &geom.prims { /* Shape / Path / Text */ }
```

## 流程

```text
源码 ──source::prepare（frontmatter、%%{init}%%、图类型）──▶ parse ──▶ Parsed（AST + 警告）
     ──layout(&dyn Metrics)──▶ Geometry（抽象单位）──render::draw──▶ Grid（字符格）
```

- `Metrics` 决定单位：`CellMetrics`（终端：1 单位 = 1 格，坐标取整）、`PixelMetrics`（近似像素；GUI
  应实现自己的 `Metrics`，用真实字形测量）。
- `TermDiagram::render(width)` 依次尝试：舒展间距 → 紧凑间距 → 标签折行 24 / 16 / 10 列，取第一个
  放得下的；都放不下时返回最窄的那档，`fits = false`、`needed_width` 是需要的列数（宿主横向滚动）。
  绝不截断或叠字。

## 支持的语法

### flowchart / graph

| 类别 | 支持 |
|---|---|
| 方向 | `TB` `TD` `BT` `LR` `RL`；子图里的 `direction`（子图有边连到外面时沿用父图方向；与外面没有边时用自己的 `direction`，没写时与父图交替：`TB` → `LR`，其余 → `TB`，与 mermaid 一致） |
| 节点形状 | `[ ]` `( )` `([ ])` `[[ ]]` `[( )]` `(( ))` `((( )))` `> ]` `{ }` `{{ }}` `[/ /]` `[\ \]` `[/ \]` `[\ /]`；`A@{ shape: …, label: "…" }`（v11 形状表的名字与别名，约 50 种；没有专门画法的如 `folder`、`bang` 画成相近形状并警告） |
| 边 | `-->` `---` `-.->` `-.-` `==>` `===` `--o` `--x` `<-->` `o--o` `x--x` `~~~`（不可见）；长度变体 `--->` `-..->` `====>`（多跨层）；边 id `A e1@--> B` |
| 边标签 | `-- 文字 -->`、`-->|文字|`、`-. 文字 .->`、`== 文字 ==>`、引号与 Markdown 字符串 |
| 链式 | `A --> B --> C`、`A & B --> C & D`、下一行以连线开头时接续 |
| 子图 | `subgraph id [标题]` / `subgraph "标题"` / `subgraph 标题文字` … `end`，可嵌套；边可以连到子图 id；在别的子图里提到的子图 id 嵌进那个子图；有边跨边界的子图做复合布局（跨多层、兄弟子图并排、边从边框进出），没有的单独布局 |
| 样式 | `classDef`（含 `default`）、`class a,b c`、`A:::c`、`style`（fill / stroke / color / stroke-width / stroke-dasharray / font-weight）、`linkStyle 0,1` / `linkStyle default` |
| 文字 | `"引号"`、`` "`Markdown`" ``（粗体 / 斜体 / 代码 / 换行）、`<br>`、`<b>` `<i>` 等标签、`#quot;` `#9829;` `&amp;` 实体、CJK（按显示宽度） |
| 曲线 | 默认 `basis`；`flowchart.curve`、`linkStyle … interpolate`、`e1@{ curve: … }`（矢量后端画曲线，终端是正交折线） |
| 配置 | frontmatter `config:` 与 `%%{init: …}%%`：`curve`、`nodeSpacing`、`rankSpacing`、`wrappingWidth`、`theme`、`themeVariables` |
| 其他 | `%%` 注释、`;` 分隔、YAML frontmatter 的 `title`、`accTitle` / `accDescr`（忽略） |

### sequenceDiagram

见 `src/sequence/` 的模块文档：参与者（participant / actor / 别名 / `@{ "type": … }`）、
`create` / `destroy`（销毁处画框）、全部消息箭头（`->>` `-->>` `->` `-->` `-x` `--x` `-)` `--)` `<<->>` `<<-->>`、
半箭头 `-|\` `-|/` `-\\` `-//` 及反向、中心连接 `A()->>()B`）、配置 `mirrorActors` / `actorMargin` /
`messageMargin` / `width` / `height` / `wrap`、
`activate` / `deactivate` 与 `+` / `-`、`Note left of / right of / over A,B`、
`loop` `alt`/`else` `opt` `par`/`and` `critical`/`option` `break` `rect`（可嵌套）、`autonumber`、`box`、`title`。

## 语料验收

mermaid 仓库文档与测试里抽出的 785 个 flowchart、381 个 sequenceDiagram（`gallery`，100 与 60 列）：
没有 panic；布局自检零问题；3 个解析错误都来自 mermaid 自己"应当报错"的测试（不闭合的括号、引号）。

## 不支持（解析时给警告并降级，不会失败）

- `click` / `callback` / `href` 交互（终端没有链接目标）。
- 配置里与布局 / 外观有关但没实现的键（`look: handDrawn`、`layout: elk`、`fontFamily` 等）：汇成一条警告。
- 节点图标 / 图片（`icon:`、`img:`、`fa:fa-car` 只显示文字）、边动画（`e1@{ animate: true }`）。
- 序列图消息的 `wrap:` 前缀（只去掉前缀；整图的 `sequence.wrap` 支持）。
- 字号、字体、透明度、圆角等样式属性。
- flowchart 的步骤动画扩展（`flowchart step …`）、`flowchart-elk` 的 ELK 专有选项（按普通 flowchart 画）。
- 其他图类型（`classDiagram`、`stateDiagram` 等）：解析报错，提示支持的类型。

## 不可信输入的上限（`diag::Limits`）

Markdown 是不可信输入。默认：源码 256 KiB、2 000 个节点、5 000 条边、5 000 条序列语句、200 个参与者、
嵌套 24 层、单个标签 1 000 字符（超出截断并警告）、分层图 60 000 个节点（含长边的虚拟节点）、
4 000 000 个字符格。超出时返回带行列与建议的错误；解析器不递归，深度嵌套与超大输入都在毫秒级失败。

## 工具

```sh
cargo run -q -p termdiagram --example render -- a.mmd --width 80        # 渲染 .mmd 或 .md 里的每个 mermaid 块
cargo run -q -p termdiagram --example render -- a.mmd --dump            # 打印几何 IR
cargo run -q -p termdiagram --example validate -- --strict doc.md       # 检查 mermaid 块（错误 / 警告 / 布局自检）
cargo run -q -p termchart --example validate -- --strict doc.md         # 同时检查 ```chart 与 ```mermaid
cargo run --release -p termdiagram --example gallery -- <dir-of-mmd>... --out /tmp/gallery --widths 100,60
```

`gallery` 对每个文件按各宽度渲染出 `.txt` / `.ansi` 快照，统计解析成功 / 警告 / 错误 / panic，并对每个
布局跑 `check::flowchart_issues` / `geometry_issues` / `grid_issues`（框重叠、子图包住成员、边端点在边框上、
折线只有横竖段、字符格对齐），报告写到 `<out>/report.txt`。

## 与 mermaid 对照（保真度）

```sh
crates/termdiagram/tools/mermaid-ref/render-refs.sh                      # 固定版本 mermaid CLI 渲染参考图（缓存）
cargo run --release -p eguidiagram --features offscreen --example compare -- \
  --out /tmp/compare [--baseline old/scores.tsv] [--shots 098,s:001]
```

结构级容差分（框 IoU、文字与线的位置，对齐后）与像素严格分，按特性分桶。当前（mean error %，越小越好）：

| | 容差 前 → 后 | 严格 前 → 后 |
|---|---|---|
| flowchart（755） | 36.4 → 29.8 | 76.9 → 60.8 |
| 其中带子图（184） | 63.0 → 48.8 | 86.4 → 77.9 |
| sequenceDiagram（362） | 35.4 → 28.1 | 91.7 → 71.0 |

方法与分桶表见 `docs/mermaid-design.md` §12。

## 测试与性能

```sh
cargo test -p termdiagram                                     # 单元测试（解析各语法、布局不变量、上限）
cargo test -p termdiagram --release --test perf_gates -- --nocapture
cargo test -p termdiagram --release --test robustness -- --nocapture   # 随机 / 变异输入：不 panic、限时、有界
```

| 场景（release） | 布局耗时 |
|---|---|
| 200 节点 flowchart（子图、标签、长边、回边），字符格 | ≈ 13 ms |
| 200 节点 / 20 个子图、大量跨子图边的复合图 | ≈ 32 ms |
| 同上，像素度量 | ≈ 12 ms |
| 300 条消息 sequenceDiagram（片段、便签、自动编号），字符格 / 像素 | ≈ 0.7 ms / 0.8 ms |

上限（50 ms）固化在 `tests/perf_gates.rs`。

## 许可证

MIT OR Apache-2.0。语法参考了 mermaid 的文档与测试用例（MIT），没有移植 mermaid 的代码。
