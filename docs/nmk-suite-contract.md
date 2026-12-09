# NMK 本机 Suite 契约

项目的 Makefile 提供 `qa-catalog` 和 `qa-run`。gsdv 在候选提交的独立 checkout 中执行这两个入口，日志和 Archive 归 workspace store。gsdv 清除继承的 `QA_*` 配置，再为本机运行注入该次任务的参数。

| 入口 | 输入及输出 |
| --- | --- |
| `qa-catalog` | 使用 `QA_OUTPUT_DIR` 和 `QA_PROFILE=0`。stdout 输出一个 schema 1 Catalog JSON。 |
| `qa-run` | 接收 `QA_RUN_ID`、`QA_SUITE`、`QA_SUITE_MODE`、`QA_OUTPUT_DIR`、`QA_PROFILE=0`、`BUILD_ERROR_FILE`；恰好持有一个租约时另传 `LEASE`。 |

`qa-run` 在 `$QA_OUTPUT_DIR/archive/$QA_SUITE/$QA_RUN_ID/` 发布 `result.json`，gsdv 只读这个文件。Makefile 符合 my_ci 的 Makefile 规范即可，与 my_ci 的实现无关。

Catalog 或 `result.json` 的内容不合规（解析失败、Suite 定义非法、同一 step 两个同类 Suite、run ID 或 round 不对、Feature 重复或缺失）算 Suite 违反契约，判 `failed`，计入连续失败；跑不出结果（make 失败、被杀、超时、写了 `BUILD_ERROR_FILE`、没发布 `result.json`、租约失败）判 `invalid` 并重跑一次。Suite 声明的资源正被占用时，它让出运行目录等待，后面不冲突的运行先跑。gsdv 匹配带 `nmk:<step>` 标签的本机 `controlled` Suite，使用 `<step>/<case>` 匹配 Feature。所需 Feature 必须在每次 measured round 通过。Benchmark 的 `nmk-target` 断言必须通过，消息必须包含 step 中约定的目标原文。

K 用 `gsdv nmk run CHANGE --plan PLAN` 自测分支头。一次调用覆盖排队、执行和归档。项目可通过 `qa-run` 的 stderr 实时报告阶段或诊断。K 持续读取同一命令会话，stdout 最终返回一个 JSON，其中 `probe` 为用例判定，`candidate` 和 `evidence` 分别给出提交和证据目录。Ctrl-C 或结束调用进程会取消本次自测，并释放已取得的资源。切换界面时命令继续运行。

`result` 会在包含主干和交付的候选提交上运行 gate。用户验收后，如果主干已前移，gsdv 会在新的合入候选上复跑。无效运行重试一次，缺用例和用例失败会阻塞交付。声明 exclusive claim 的 Suite 通过项目的 `lease-acquire`、`lease-hold` 和 `lease-release` 持有资源。

GUI 和 TUI 的「NMK 设置」可设置全局 Suite 并发数。留空时使用启动环境中的 `GSDV_NMK_RUN_DIRS`，未设置时为 3。保存立即作用于排队的运行，调低上限时已开始的 Suite 正常完成。独占资源仍由项目租约控制。

## 项目 Makefile 示例

项目在仓库根目录提交一份 Makefile。目标名、环境变量和输出遵循 my_ci 的 Makefile 规范。step 描述 case 和通过条件。K 用项目自己的工具实现 Suite，并通过 Makefile 运行它。下面的 `./scripts/qa` 是项目提供的命令。

```makefile
.PHONY: qa-catalog qa-run

qa-catalog:
	@exec ./scripts/qa catalog

qa-run:
	@exec ./scripts/qa run
```

`catalog` 把 Catalog JSON 写到 stdout。`run` 从环境读取 Suite 名称和运行 ID，执行该 Suite，将结果写入上表约定的目录。gsdv 在本机通过这两个目标验收候选提交。
