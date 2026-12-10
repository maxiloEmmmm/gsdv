# mermaid

Mermaid 子集（`flowchart` / `graph` 与 `sequenceDiagram`）的前端：手写解析、frontmatter 与 `%%{init}%%`
配置，产出 `diagram` 的图模型（`diagram::Parsed`）。布局在 `crates/diagram`，绘制在 `crates/termdiagram`
（终端）与 `crates/eguidiagram`（egui）。设计见仓库 `docs/mermaid-design.md`。

## 快速上手

```rust
use diagram::term::TermDiagram;

let parsed = mermaid::parse("flowchart LR\n  A[Start] --> B{OK?}\n  B -->|yes| C([Done])")?;
for w in &parsed.warnings {
    eprintln!("{w}");                       // 不支持的写法：带行列与改法建议
}
let mut d = TermDiagram::new(parsed);
let r = d.render(80)?;                      // 按宽度缓存各档布局
print!("{}", r.grid.to_ansi());             // 或 to_plain()；r.fits / r.needed_width 告诉宿主是否要横向滚动
```

```text
┌───────┐       ╱───╲        ╭────────╮
│ Start ├─────▶< OK? >─ yes ▶(  Done  )
└───────┘       ╲───╱        ╰────────╯
```

GUI：`eguidiagram::layout::layout(&parsed, Some(ctx), &eguidiagram::Style::mermaid())` 排版，`eguidiagram::paint` 画。

## 流程

```text
源码 ──source::prepare（上限、frontmatter、%%{init}%%、图类型）──▶ flowchart / sequence 解析
     ──▶ diagram::Parsed（模型 + config::from_flat 解释过的配置 + 警告）
```

- `config`：两处配置摊平成 `a.b.c = 值`，只解释影响布局或外观的键（`diagram::config::Config`），其余汇成一条警告。
- `markdown`：找 Markdown 里的 ```` ```mermaid ```` 块；`validate`（feature，默认开）：解析 + 终端排版 + 布局自检，
  `chart-check` 与 termchart 的 `validate` 示例共用。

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
| 动画 | 边流动 `e1@{ animate: true }`（= fast）、`e1@{ animation: fast \| slow }`（虚线 9,5，fast 45 px/s、slow 18 px/s，从起点流向终点）→ `Flowchart::flows`；边 id 是显式 `e1@` 或 mermaid 默认 `L_起点_终点_n`（同一对端点第二条起 `n` 是"前面的条数 + 1"），撞了加 `_2`；同一个显式 id 归第一条边。flowchart 与序列图都带 gsdv 的默认过渡（`Motion::mermaid_default()`：重写时平移 / 淡入淡出，首次显示不播）。节点 `@{ animate / animation }` 静默忽略 |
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
- 节点图标 / 图片（`icon:`、`img:` 只显示文字；`fa:fa-check` 这类有等价单宽符号的画成 `√` `×` `●` `★` 箭头等，
  其余图标去掉）。
- 用 `classDef` 写 `animation:` 的边动画（mermaid 文档的另一种写法）不解析，只认 `e1@{ animate / animation }`。
- `flowchart-elk` / `layout: elk`、`look: handDrawn`：警告，按普通分层布局、普通外观画。

序列图消息与便签的 `wrap:` / `nowrap:` 前缀逐条生效（`wrap:` 按 150px / 24 列折行）；没有任何折行设置时，
超过三倍参与者宽度的长标签也会折行（有意偏离 mermaid，见 `docs/mermaid-design.md` §14）。
- 字号、字体、透明度、圆角等样式属性。
- flowchart 的步骤动画扩展（`flowchart step …`）、`flowchart-elk` 的 ELK 专有选项（按普通 flowchart 画）。
- 其他图类型（`classDiagram`、`stateDiagram` 等）：解析报错，提示支持的类型。

## 不可信输入的上限（`diag::Limits`）

Markdown 是不可信输入。默认：源码 256 KiB、2 000 个节点、5 000 条边、5 000 条序列语句、200 个参与者、
嵌套 24 层、单个标签 1 000 字符（超出截断并警告）、分层图 60 000 个节点（含长边的虚拟节点）、
4 000 000 个字符格。超出时返回带行列与建议的错误；解析器不递归，深度嵌套与超大输入都在毫秒级失败。

## 工具

```sh
cd crates/mermaid
cargo run -q --example render -- a.mmd --width 80         # 渲染 .mmd 或 .md 里的每个 mermaid 块
cargo run -q --example render -- a.mmd --dump             # 打印几何 IR
cargo run -q --example validate -- --strict doc.md        # 检查 mermaid 块（错误 / 警告 / 布局自检）
cargo run --release --example gallery -- <dir-of-mmd>... --out /tmp/gallery --widths 100,60
cd ../termchart && cargo run -q --example validate -- --strict doc.md   # 同时检查 ```chart 与 ```mermaid
```

`gallery` 对每个文件按各宽度渲染出 `.txt` / `.ansi` 快照，统计解析成功 / 警告 / 错误 / panic，并对每个
布局跑 `check::flowchart_issues` / `geometry_issues` / `grid_issues`（框重叠、子图包住成员、边端点在边框上、
折线只有横竖段、字符格对齐），报告写到 `<out>/report.txt`。

## 与 mermaid 对照（保真度）

```sh
crates/mermaid/tools/corpus.sh                    # 语料：固定提交的 mermaid 浅克隆 + 抽取，写到 ~/.cache/gsdv-work/mermaid/corpus
crates/mermaid/tools/mermaid-ref/render-refs.sh   # 可选：固定版本 mermaid CLI 渲染参考图（缓存到 …/mermaid/ref）
cd crates/eguidiagram && cargo run --release --features offscreen --example compare -- \
  --out /tmp/compare [--baseline old/scores.tsv] [--shots 098,s:001] [--before-shots old/shots]
```

结构级容差分（框 IoU、文字与线的位置，对齐后）与像素严格分，按特性分桶；另有边的交叉数（我们 / 参考）
与有意偏离（`tools/mermaid-ref/deviations.tsv`，报告里单列，并给出不含偏离的分数）。当前语料（mermaid@11.12.0，
mean error %，越小越好）：

| | 容差 前 → 后 | 严格 前 → 后 | 交叉 前 → 后（mermaid） |
|---|---|---|---|
| flowchart（429） | 28.0 → 26.8 | 58.4 → 57.9 | 110 → 47（67） |
| 其中带子图（102） | 50.7 → 48.1 | 77.0 → 76.1 | 30 → 6（13） |
| sequenceDiagram（231） | 28.0 → 26.7 | 69.0 → 68.6 | — |

方法与分桶表见 `docs/mermaid-design.md` §12、§14。

## 浏览

比视口大的图由画家浏览：`eguidiagram::view::show`（拖动、有焦点时滚轮、Ctrl/Cmd + 滚轮缩放、方向键、
`+ - 0 1`、双击、小地图）与 `termdiagram::view`（方向键 / `hjkl`、滚轮、Shift + 滚轮、拖动、可选小地图），
时序图滚动时参与者行冻结在顶部。状态机在 `vizcomp::pan_zoom` / `vizcomp::minimap`。试用：

```sh
cd crates/eguidiagram && cargo run --release --features demo --example browse -- a.mmd
cd crates/termdiagram && cargo run --release --example browse_tui -- a.mmd
```

## 测试

```sh
cd crates/mermaid
cargo test                                                 # 解析各语法、端到端布局不变量、上限
cargo test --release --test robustness -- --nocapture      # 随机 / 变异输入：不 panic、限时、有界
```

布局性能关卡在 `crates/diagram/tests/perf_gates.rs`。

## 许可证

MIT OR Apache-2.0。语法参考了 mermaid 的文档与测试用例（MIT），没有移植 mermaid 的代码。
