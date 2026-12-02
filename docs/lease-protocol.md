# 资源租约协议（Makefile 入口）

agent 需要独占或限量资源（真实桌面、虚拟桌面、测试设备、共享环境……）时，统一通过**项目仓库根目录 Makefile** 的三个入口申请、续约、归还。gsdv 只定义入口名和输出约定，不实现、不调度、不持有任何资源。

## 职责划分

| 角色 | 负责 | 不负责 |
|---|---|---|
| 资源提供方（项目 Makefile 包装的基础设施，如 deskd） | 容量、FIFO 排队、**阻塞等待**、heartbeat + TTL 回收、释放时清理资源 | 知道谁是 agent、agent 何时停放 |
| agent | 申请 → 立刻后台 hold → 使用 → 释放 | 轮询空位（等待由提供方阻塞完成） |
| gsdv | 停放 / 熔断时把 agent **进程树杀干净**（见下文） | 调用 `lease-release`、读租约状态、排队、重试 |

持有者死亡后的归还只靠两条：hold 进程收到 SIGTERM / 父进程消失时主动 release；被 SIGKILL 时由提供方的 TTL 过期回收。

## 入口

在仓库根目录执行，调用方式固定为：

```sh
make -s --no-print-directory -C <repo-root> <target> VAR=...
```

`-s` 和配方行的 `@` 保证 make 不把命令回显到 stdout；`--no-print-directory` 去掉递归 make 的目录行。

| 目标 | 输入 | 行为 | stdout |
|---|---|---|---|
| `lease-acquire` | `KIND=<kind>`（必填），`WAIT=1`，`WAIT_TIMEOUT=<秒>`，`TICKET=<ticket>` | 申请一个租约；`WAIT=1` 时阻塞直到拿到或超时 | 一行 JSON：租约或错误 |
| `lease-hold` | `LEASE=<id>`（必填） | 前台常驻，周期续约；SIGTERM / SIGHUP / SIGINT 或父进程退出时释放后退出 | 结束时一行 JSON |
| `lease-release` | `LEASE=<id>`（必填） | 释放；幂等 | 一行 JSON |

### KIND

- 小写标识符，含义由项目定义，例如 `desktop`、`vdesk`、`android`、`staging-db`。
- `desktop` 保留给**真实桌面独占**（容量 1），对应 gsdv 的 `--needs desktop`。
- 项目不认识的 KIND 按协议输入错误处理（`bad_request`，退出 2）。

### WAIT / WAIT_TIMEOUT / TICKET

- 不带 `WAIT`：有空位就拿，没有立刻返回 `capacity_exhausted`。
- `WAIT=1`：阻塞在提供方，有空位才返回。agent 跑这一条命令即可，不空转、不轮询。
- `WAIT_TIMEOUT` 默认 540 秒，必须小于 agent 单条命令上限（约 600 秒）；提供方负责截断非法值。
- 等待按 KIND **FIFO**；不等待的申请不能插队到排队者前面。
- 超时返回 `capacity_exhausted`，带 `queue_position`（从 1 开始），提供方支持续排时还带 `ticket`。再跑一次带上 `TICKET=<ticket>`（隐含 `WAIT=1`）可保留原位置接着等。ticket 的保留期由提供方定（deskd 为 60 秒）。不支持续排的提供方忽略 `TICKET`，不得因此失败。
- 等待中的申请进程被杀（连接断开）即退出队列；提供方在那一刻刚分配的租约要立即收回。

## 输出约定

1. **stdout 只输出一个 JSON 对象，占一行**，成功和失败都一样。日志、进度、诊断一律走 stderr。
2. 成功：

   ```json
   {"ok": true, "lease_id": "5c2836f212c6", "kind": "desktop", "ttl_s": 300, "...": "提供方字段"}
   ```

   必有字段：`ok`、`lease_id`（不透明字符串）、`kind`、`ttl_s`（不续约时的存活秒数）。其余是提供方字段，例如 deskd 的 `display_id`、`bounds`、`data_root`、`expires_at`。

3. 失败：

   ```json
   {"ok": false, "error": {"code": "capacity_exhausted", "message": "…", "queue_position": 2, "ticket": "71d5a468de67"}}
   ```

| `error.code` | 含义 | 配方退出码 | 调用方动作 |
|---|---|---|---|
| `bad_request` | 协议输入缺失或非法（无 KIND / LEASE、未知 KIND） | 2 | 修正调用，不重试 |
| `capacity_exhausted` | 无空位；`WAIT=1` 时表示等待超时，必带 `queue_position` | 75（EX_TEMPFAIL） | 带 `TICKET` 再跑一次接着等 |
| `not_found` | `LEASE` 不存在或已过期（hold 时出现） | 1 | 视为租约已丢失 |
| 其它 | 提供方自定义（如 `daemon_unavailable`） | 1 | 视为失败，看 `message` |

### 退出码

配方本身按上表返回 0 / 75 / 2 / 1，项目脚本被直接调用时可以按退出码分支。**但经过 make 后，任何非 0 的配方退出码都会变成 2**（GNU make 的退出码只有 0 / 1 / 2，已在 make 3.81 上验证 `exit 75` → 2）。因此通过 make 调用时：

- 退出码只用来区分成功（0）和失败（非 0）；
- 失败原因**一律读 stdout JSON 的 `error.code`**，不能用退出码区分超时和输入错误。

## lease-hold

- 先续约一次，确认租约存在并取得 `ttl_s`，然后每隔约 `ttl_s / 3` 续约一次（提供方可调，最长 60 秒）。
- 收到 SIGTERM / SIGHUP / SIGINT，或**父进程退出**：先 release，然后输出一行 JSON 并以 0 退出。
- 租约已不存在（被释放或过期）时输出 `not_found` 并以非 0 退出。agent 自己先 `lease-release` 时也会这样，属于正常情况。
- 配方用 `exec` 启动常驻进程，让 make 成为它的直接父进程：make 收到 SIGTERM 会转发给子进程，make 被 SIGKILL 时由父进程监视触发释放（两种情况都已验证）。
- agent 要用**自己会话的后台任务机制**运行它，让它随 agent 会话一起死。例如 Claude Code 的 Bash `run_in_background`。不要在一条很快结束的 shell 命令里写 `make lease-hold … &`：那个 shell 就是父进程，它一退出租约就被释放了。
- 拿到租约后必须在 `ttl_s` 内启动 hold。

## lease-release

- 幂等：租约不存在或已过期时也返回 `{"ok": true, "lease_id": "…", "released": false}`。
- 释放时由提供方清理该租约下的进程和资源。

## 多资源规则

- 同一 agent 需要多种 KIND 时，**按 KIND 名字典序**逐个申请（例如 `desktop` 先于 `vdesk`）。全局顺序固定，持有一个再等下一个也不会形成环形等待。
- 每拿到一个就**立刻后台 hold**，然后再申请下一个；等待后一个期间前一个靠 hold 续约，不会过期。
- 放弃时按申请的逆序释放（或直接结束各 hold 进程）。
- 同一 KIND 需要多个时同样逐个申请，一次只排一个队。

## gsdv 的职责

agent 被停放、熔断或结束时，gsdv 只做一件事：杀掉 agent 的**整棵进程树**。

1. 向进程树（含后台任务）发 SIGTERM；
2. 宽限至少 3 秒，让 hold 进程完成 release；
3. 对仍存活的进程发 SIGKILL。

gsdv 不调用 `lease-release`，不读、不缓存、不转交租约。被 SIGKILL 的 hold 无法释放，由提供方 TTL 回收（deskd：TTL + 最多 5 秒清扫）。

## agent 使用流程

```sh
# 1. 申请（阻塞）。超时：error.code == capacity_exhausted，带 TICKET 再跑同一条命令
J=$(make -s --no-print-directory lease-acquire KIND=desktop WAIT=1)
#    {"ok":false,"error":{"code":"capacity_exhausted","queue_position":2,"ticket":"71d5…"}}
J=$(make -s --no-print-directory lease-acquire KIND=desktop TICKET=71d5…)
L=$(printf '%s' "$J" | jq -r .lease_id)

# 2. 后台持有（agent 的后台任务，随会话一起死）
make -s --no-print-directory lease-hold LEASE=$L

# 3. 使用：按提供方字段工作（deskd: bounds / display_id / data_root …）

# 4. 归还（hold 随后发现租约不存在并自行退出；也可以直接结束 hold 进程）
make -s --no-print-directory lease-release LEASE=$L
```

## 提供方实现清单

- [ ] 三个 `.PHONY` 目标，配方行全部 `@`，stdout 只有一个 JSON 对象。
- [ ] 输入缺失 / 未知 KIND：输出 `bad_request` JSON，退出 2。
- [ ] `WAIT=1` 在提供方阻塞（服务端排队，比如长连接或 SSE watch），客户端不轮询；FIFO；默认 540 秒超时；超时返回 `capacity_exhausted` 和 `queue_position`。
- [ ] 等待进程被杀即退出队列。
- [ ] heartbeat + TTL；TTL 过期后自动回收并清理资源。
- [ ] hold：周期续约；收到信号或父进程退出时释放；用 `exec` 启动。
- [ ] release 幂等。

## 示例：me-nsh 用 deskctl 实现

deskd（`deskctl`）原生提供阻塞等待（`lease --wait`）、FIFO、ticket 续排、`hold` 和 TTL，Makefile 只需转换参数和 release 的幂等语义。deskctl 本身也遵守“stdout 一行 JSON、`capacity_exhausted` 退出 75、用法错误退出 2”。

```make
# ---- 资源租约协议（gsdv docs/lease-protocol.md），由 deskd 提供 ----
DESKCTL ?= $(HOME)/Library/Application Support/deskd/bin/deskctl
WAIT_TIMEOUT ?= 540
# 协议输入错误：stdout 一行 JSON 后退出 2，例如 $(call lease_bad,LEASE is required)。
lease_bad = { printf '{"ok":false,"error":{"code":"bad_request","message":"%s"}}\n' "$(1)"; exit 2; }

.PHONY: lease-acquire lease-hold lease-release

# KIND=desktop：真实桌面独占；KIND=vdesk：deskd 虚拟桌面。
lease-acquire:
	@case "$(KIND)" in desktop|vdesk) ;; *) $(call lease_bad,KIND must be desktop or vdesk) ;; esac; \
	exec "$(DESKCTL)" lease --kind "$(KIND)" --name me-nsh \
	  $(if $(filter 1,$(WAIT)),--wait --wait-timeout "$(WAIT_TIMEOUT)") \
	  $(if $(TICKET),--wait-timeout "$(WAIT_TIMEOUT)" --ticket "$(TICKET)")

# exec：make 是 hold 的直接父进程，make 死亡或转发 SIGTERM 时 hold 释放租约。
lease-hold:
	@[ -n "$(LEASE)" ] || $(call lease_bad,LEASE is required); \
	exec "$(DESKCTL)" hold "$(LEASE)"

# 幂等：not_found（已释放 / 已过期）也算成功。
lease-release:
	@[ -n "$(LEASE)" ] || $(call lease_bad,LEASE is required); \
	out=$$("$(DESKCTL)" release "$(LEASE)"); rc=$$?; \
	if [ $$rc -eq 0 ]; then echo "$$out"; \
	elif [ "$$(echo "$$out" | jq -r .error.code)" = not_found ]; then \
	  printf '{"ok":true,"lease_id":"%s","released":false}\n' "$(LEASE)"; \
	else echo "$$out"; exit $$rc; fi
```

已对私有 deskd 验证：缺 KIND → `bad_request`；`KIND=desktop` 返回含 `lease_id`、`kind`、`ttl_s`、`bounds` 的一行 JSON；`WAIT=1 WAIT_TIMEOUT=1` 返回 `capacity_exhausted`、`queue_position` 和 `ticket`，带 `TICKET` 再跑保留原位置；向 make 发 SIGTERM 或 SIGKILL 后 hold 都会释放租约；重复 release 返回 `ok: true`。

deskd 的线协议、字段和错误码见 deskd 仓库的 `PROTOCOL.md`。
