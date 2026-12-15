# NMK Suite 契约

gsdv 用 step 所在仓库根 Makefile 的两个入口验收 step（多仓库工作区里每个仓库各自提供自己的 Makefile，互不相干）：`make nmk-catalog` 列出 Suite，`make nmk-run` 跑其中一个。gsdv 只调用入口，不理解项目怎么构建、怎么测；项目也不需要知道 gsdv 的内部。step 文档描述 case 和通过条件，K 用项目自己的工具实现 Suite，并通过这两个入口暴露出来。实测 case 例外：它没有 Suite 脚本，K 实际操作运行中的系统验证（方式不限），再用 `result --case` 报告结论（见[实测 case](#实测-case)）。

实现：`crates/gsdv-core/src/nmk_contract.rs`（判别值与判定）、`crates/gsdv-core/src/nmk_runs.rs`（调用与证据）。

## 调用方式

gsdv 在候选提交的独立 checkout（运行目录 `runs/<repo-key>/rN`，每个仓库一组目录以复用构建缓存，槽位池全工作区共享）里、仓库根执行：

```sh
make -s --no-print-directory <入口>
```

- 调用前清除继承的 `NMK_*` 变量和 make 状态（`MAKEFLAGS`、`MFLAGS`、`MAKELEVEL`、`MAKEOVERRIDES`、`NOWAIT`），再只注入下表的变量。
- **stdout 只输出一个 JSON**；日志、进度、诊断一律走 stderr。gsdv 把 stderr 实时转给 `gsdv nmk run` 的调用者，并存进证据目录。
- 一次运行的总时限是 `GSDV_NMK_RUN_TIMEOUT_SECS`（默认 600 秒），到时结束进程树。

| 入口 | 输入（环境变量） | stdout |
| --- | --- | --- |
| `nmk-catalog` | 无 | Catalog JSON |
| `nmk-run` | `NMK_SUITE`、`NMK_OUTPUT_DIR`，持有租约时另有 `NMK_LEASE` | 结果 JSON |

- `NMK_SUITE`：要跑的 Suite 名，来自 Catalog。
- `NMK_OUTPUT_DIR`：本次运行这个 Suite 的证据目录，绝对路径，在仓库外，gsdv 建好且为空。截图、日志、报告等证据写到这里。
- `NMK_LEASE`：Suite 声明了 `exclusive` 资源时，gsdv 已替它持有的租约 ID，按 `exclusive` 的顺序以空格分隔；只有一个资源时就是那个 ID。没有声明资源时不设置。

入口先校验必需输入，缺失或非法时把原因写到 stderr、以退出码 2 结束，不运行任何东西。

## 退出码

| 退出码 | 含义 | gsdv 的判定 |
| --- | --- | --- |
| 0 | 跑完了；通过与否看 stdout 的 JSON | 按 JSON 判定每个 case |
| 2 | 输入非法 | 本次运行 `failed`（计入连续失败） |
| 其他、被信号杀死、超时 | 跑不出结果 | `invalid`：自动重跑一次，仍 `invalid` 时生成阻塞项交给用户 |

make 会把任何失败配方的退出码统一变成 2。gsdv 从 make 的诊断行 `make: *** [nmk-run] Error N` 还原配方自己的退出码 N，所以入口配方用 `exec` 直接运行项目命令即可。不要在入口里再递归调用 make：子 make 的任何失败对外都是 2，会被当成输入非法。

## Catalog

`nmk-catalog` 的 stdout：

```json
{"suites": [
  {"name": "keyboard", "cases": ["aaaaaa/k3f9", "aaaaaa/p2x1"], "exclusive": ["desktop"]},
  {"name": "keyboard-bench", "cases": ["aaaaaa/b7q0"]}
]}
```

| 字段 | 必填 | 说明 |
| --- | --- | --- |
| `suites[].name` | 是 | `NMK_SUITE` 的值；只含字母、数字、`.`、`_`、`-`，Catalog 内唯一 |
| `suites[].cases` | 是 | 这个 Suite 报告的 case 全名 `<step>/<case>` |
| `suites[].exclusive` | 否 | 运行期间独占的资源，即租约协议的 `KIND`（如 `desktop`）；同样的字符限制，不重复 |

- 未知字段、解析失败、名字非法或重复、同一个 case 出现在两个 Suite 里，都算 Suite 违反契约：本次运行 `failed`。
- gsdv 只运行声明了本 step 某个 case 的 Suite，同一个 Suite 只跑一次。不属于本 step 的 case 照常由 Suite 自己处理，gsdv 不看。
- gsdv 按源码树缓存 Catalog，供 M 的 K 画像统计「case 已实现 x / y」；实测 case 不需要 Suite，总算已实现，全是实测的 step 不需要 Catalog。

### case 与 step 文档的对应

step 文档的验证段：

```markdown
## [ ]aaaaaa 快捷键

### 需要验证如下
#### 快捷键打开搜索 case {#k3f9}
…
#### benchmark 搜索首屏 case 需要达到 p95 ≤ 300ms {#b7q0}
…
#### 实测 搜索框焦点 case {#f2m8}
…
```

- 每个 step 最多一个 `### 需要验证如下`；其中每个 `####` 是一个 case，标题以 `case` 结尾，末尾的 `{#xxxx}` 是 gsdv 写入的 4 位 case ID（小写字母和数字）。
- case 全名是 `<step ID>/<case ID>`，例如 `aaaaaa/k3f9`。Catalog 的 `cases` 和结果的键都用这个名字。
- 以 `benchmark ` 开头的 case 必须写 `需要达到 <目标>`。`需要达到 ` 之后、`{#` 之前的文字是目标原文，例如 `p95 ≤ 300ms`。
- 标题以 `实测` 加一个空格（半角或全角）开头的是实测 case，例如 `实测 搜索框焦点 case`、`实测　搜索框焦点 case`；不进 Catalog，见下节。`实测` 后面紧跟文字（如 `实测数据统计 case`）是普通 case。
- case 描述不写 Suite 的实现：不出现代码块、仓库里的文件路径或 `nmk-*` 目标。

### 实测 case

实测 case 没有 Suite 脚本：K 实际操作运行中的系统验证（方式不限），交付时逐个报告结论：

```sh
gsdv nmk result CHANGE TEXT --plan P --case aaaaaa/f2m8=passed --case b9x1=failed:原因
```

- `NAME` 是 case 全名或 case ID；只接受本 step 的实测 case，未知的、非实测的或重复的 case 让 `result` 直接被拒。
- `--case` 只属于 `result`；自测 `run` 不接受，实测 case 在自测里总是 `missing`。
- 一次 `result` 由文字和结论共同确定：文字和结论都相同是重复，直接答复 `duplicate`；只改结论（漏写了 `--case`，或门槛通过后发现实测 case 其实不成立）和改文字一样是新的 `result`。门槛还在排队或运行时，新的 `result` 被拒，等这次门槛的结论；门槛通过后，新的 `result` 再过一次门槛。
- 结论记下它判定的 case 文本（标题与正文）。门槛和用户验收后的复跑都拿它和规格分支上当前的 case 比较：K 报告之后 case 改过，这个 case 判 `missing`，需要重新验证并报告。
- 用户验收后的复跑只沿用这次合入的交付（落地的那些分支）在门槛通过时报告的结论。
- step 的 case 全是实测时，gsdv 不调用 `nmk-catalog` 和 `nmk-run`，仓库不需要 Makefile；混合 step 只跑非实测 case 的 Suite。

## 结果

`nmk-run` 退出码为 0 时的 stdout：

```json
{"cases": {
  "aaaaaa/k3f9": {"status": "passed"},
  "aaaaaa/p2x1": {"status": "failed", "detail": "离线横幅没有消失"},
  "aaaaaa/b7q0": {"status": "passed", "detail": "p95 = 240ms", "target": "p95 ≤ 300ms"}
}}
```

| 字段 | 必填 | 说明 |
| --- | --- | --- |
| `cases.<case>.status` | 是 | `passed` 或 `failed`：这个 case 的最终结论 |
| `cases.<case>.detail` | 否 | 给人看的说明，失败时写首要原因 |
| `cases.<case>.target` | benchmark 必填 | 本次核对的目标原文，必须与 step 文档的目标一致（忽略首尾空白） |

- 多轮测量、预热、benchmark 基线都由项目自己决定，gsdv 只看每个 case 的最终 `status`。
- stdout 不是单个合法 JSON、有未知字段、`status` 不是两个值之一：Suite 违反契约，本次运行 `failed`。

## 判定

| 情况 | case 判定 |
| --- | --- |
| step 文档没有任何 case | 整体 `missing` |
| 实测 case，K 报告了结论 | 报告的 `passed` / `failed`（原因作为说明） |
| 实测 case，K 没有报告 | `missing` |
| 实测 case，K 报告之后 case 的标题或正文改过 | `missing`（the case changed after the K verified it） |
| 没有 Suite 在 Catalog 里声明这个 case | `missing` |
| 声明它的 Suite 结果里没有这个 case | `failed` |
| benchmark 的 `target` 缺失或与文档不一致 | `failed: target mismatch`，防止实现悄悄放宽目标 |
| 其余 | 结果里的 `status` |

整体判定：有 `failed` 就是 `failed`，否则有 `missing` 就是 `missing`，否则 `passed`。`failed` 和 `missing` 都会挡住交付并回到 K；`invalid` 见上面的退出码。

## 资源租约

Suite 的 `exclusive` 资源由 gsdv 通过项目 Makefile 的 `lease-acquire` / `lease-hold` / `lease-release` 持有（gsdv 自己的[资源租约协议](lease-protocol.md)）：

1. 按资源名顺序逐个 `lease-acquire KIND=<资源>`，拿到后立即后台运行 `lease-hold KIND=<资源> LEASE=<id> OWNER=<gsdv pid>`。
2. 运行 `nmk-run`，`NMK_LEASE` 带上这些租约 ID。
3. 结束后（包括失败、取消、超时）逆序结束 `lease-hold` 并 `lease-release KIND=<资源> LEASE=<id>`。

同一 gsdv 进程内，声明同一资源的 Suite 串行；资源被占用时，等待的运行先让出运行目录，后面不冲突的运行先跑。租约申请或续约失败算跑不出结果（`invalid`）。

## 证据目录

每次尝试一个目录：`<store 目录>/nmk/<ws>/evidence/<change>/<run>/`，在仓库外，计入磁盘护栏。

```text
meta.json                  用途、候选提交、change、step 和 gsdv 的判定
catalog.json               nmk-catalog 的 stdout
catalog.stderr.log         nmk-catalog 的 stderr
<suite>.stdout.json        nmk-run 的 stdout
<suite>.stderr.log         nmk-run 的完整 stderr
output/<suite>/            NMK_OUTPUT_DIR：项目写入的证据
```

变更合入主干或撤回之前一律保留，之后再保留 7 天。

## 何时运行

- K 用 `gsdv nmk run CHANGE --plan PLAN` 自测分支头。一次调用覆盖排队、执行和判定；stderr 实时显示阶段和项目诊断，stdout 最终返回一个 JSON，其中 `probe` 为判定，`assessment` 为每个 case 的判定，`candidate` 和 `evidence` 分别是提交和证据目录。Ctrl-C 或结束调用进程会取消本次自测，并释放已取得的租约。
- `result` 在「目标分支 + 交付」的候选提交上跑 gate。用户验收后，如果目标分支已前移，gsdv 在新的合入候选上复跑。
- step 的 case 一律从该仓库规格分支上的文档读取，不从候选提交读（发版线上的文档可能过时）。
- GUI 和 TUI 的「NMK 设置」可设置全局 Suite 并发数。留空时使用启动环境中的 `GSDV_NMK_RUN_DIRS`，未设置时为 3。保存立即作用于排队的运行，调低上限时已开始的 Suite 正常完成。

## 最小样例 Makefile

```makefile
.PHONY: nmk-catalog nmk-run
SUITES := keyboard keyboard-bench

nmk-catalog:
	@exec ./scripts/suite catalog

nmk-run:
	@case " $(SUITES) " in *" $$NMK_SUITE "*) ;; *) echo "nmk-run: unknown NMK_SUITE '$$NMK_SUITE'" >&2; exit 2;; esac
	@case "$$NMK_OUTPUT_DIR" in /*) ;; *) echo "nmk-run: NMK_OUTPUT_DIR must be an absolute path" >&2; exit 2;; esac
	@test -d "$$NMK_OUTPUT_DIR" || { echo "nmk-run: NMK_OUTPUT_DIR is not a directory" >&2; exit 2; }
	@if [ "$$NMK_SUITE" = keyboard ] && [ -z "$$NMK_LEASE" ]; then echo "nmk-run: keyboard needs NMK_LEASE" >&2; exit 2; fi
	@exec ./scripts/suite run "$$NMK_SUITE"
```

`./scripts/suite` 是项目自己的命令：`catalog` 把上文的 Catalog 打印到 stdout；`run` 跑完 Suite，把证据写进 `$NMK_OUTPUT_DIR`，把结果 JSON 打印到 stdout 并以 0 退出；构建失败、设备掉线等跑不出结果的情况以 2 以外的非零码退出。声明了 `exclusive` 的项目同时提供租约协议的三个入口。
