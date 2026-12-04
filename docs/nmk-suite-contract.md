# NMK 本机 Suite 契约

项目的 Makefile 提供 `qa-catalog` 和 `qa-run`。gsdv 在候选提交的独立 checkout 中执行这两个入口，日志和 Archive 归 workspace store。gsdv 清除继承的 `QA_*` 配置，再为本机运行注入该次任务的参数。

| 入口 | 输入及输出 |
| --- | --- |
| `qa-catalog` | 使用 `QA_OUTPUT_DIR` 和 `QA_PROFILE=0`。stdout 输出一个 schema 1 Catalog JSON。 |
| `qa-prepare` | Catalog 声明 `campaign_prepare: true` 时执行，接收 `QA_CAMPAIGN_ID`。 |
| `qa-run` | 接收 `QA_RUN_ID`、`QA_SUITE`、`QA_SUITE_MODE`、`QA_RUNTIME_PROFILE`、`QA_OUTPUT_DIR`、`QA_HISTORY_DIR`、`BUILD_ERROR_FILE`、`CARGO_TARGET_DIR`。Catalog 生成 bundle 时另传 `QA_BUNDLE_DIR`。 |

`qa-run` 在 `$QA_OUTPUT_DIR/archive/$QA_SUITE/$QA_RUN_ID/` 发布 `manifest.json`、`result.json` 和 `report.json`。gsdv 匹配带 `nmk:<step>` 标签的本机 `controlled` Suite，使用 `<step>/<case>` 匹配 Feature。所需 Feature 必须在每次 measured round 通过。Benchmark 的 `nmk-target` 断言必须通过，消息必须包含 step 中约定的目标原文。

K 用 `gsdv nmk run CHANGE --plan PLAN` 自测分支头。`result` 会在包含主干和交付的候选提交上运行 gate。用户验收后，如果主干已前移，gsdv 会在新的合入候选上复跑。无效运行重试一次，缺用例和用例失败会阻塞交付。声明 exclusive claim 的 Suite 通过项目的 `lease-acquire`、`lease-hold` 和 `lease-release` 持有资源。
