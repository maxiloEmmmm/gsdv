use crate::data::AppLanguage;

/// 翻译静态 GUI 文案，未收录时保留英文源文本。
pub fn text(language: AppLanguage, source: &'static str) -> &'static str {
    match language {
        AppLanguage::English => source,
        AppLanguage::Chinese => chinese_text(source),
        AppLanguage::Japanese => japanese_text(source),
    }
}

/// 翻译带命名占位符的 GUI 文案，适用于少量动态数字或名称。
pub fn text_with_arg(
    language: AppLanguage,
    source: &'static str,
    placeholder: &'static str,
    value: impl AsRef<str>,
) -> String {
    text(language, source).replace(placeholder, value.as_ref())
}

/// 返回简体中文静态文案。
fn chinese_text(source: &'static str) -> &'static str {
    match source {
        "[View in the GUI]" => "[gui中查看]",
        "interrupted" => "已中断",
        "done" => "完成",
        "failed" => "失败",
        "ended" => "已结束",
        "running" => "运行中",
        "Busy" => "工作中",
        "Idle" => "空闲",
        "Error" => "出错",
        "Unknown" => "未知",
        "Waiting for content…" => "等待内容…",
        "Close panel" => "关闭面板",
        "Hide panel (F3)" => "收起面板（F3）",
        "Dock right (F4 cycles layout)" => "停靠在右侧（F4 换位置）",
        "Dock at bottom (F4 cycles layout)" => "停靠在下方（F4 换位置）",
        "Open as modal (F4 cycles layout)" => "弹窗显示（F4 换位置）",
        "Show live panel (F3)" => "显示面板（F3）",
        "Preparing chart…" => "正在准备图表…",
        "Loading image…" => "正在加载图片…",
        "Switch between Agents and N:M:K" => "切换 Agents 和 N:M:K",
        "Back from the open terminal or document" => "从打开的终端或文档返回",
        "Develop" => "开发",
        "Verify" => "验证",
        "Land" => "合入",
        "For you" => "等你",
        "Wait" => "等",
        "failed: case \"{detail}\"" => "没过：用例「{detail}」",
        "failed: {detail}" => "没过：{detail}",
        "sent back: {detail}" => "退回：{detail}",
        "conflicts with the target branch" => "和目标分支冲突",
        "start {detail} (stopped)" => "启动 {detail}（已停）",
        "start {detail} (its process ended: {status})" => "启动 {detail}（进程已退出：{status}）",
        "{detail} has no git identity" => "{detail} 没有 git 身份",
        "look at {detail}'s terminal: it never connected" => "看 {detail} 的终端：一直没连上",
        "settle the test machines and how tests run" => "先定测试机和测试怎么跑",
        "confirm the resume (paused: {detail})" => "确认恢复（已暂停：{detail}）",
        "no K on it yet" => "等派工",
        "no K on it yet, {detail} is idle" => "等派工，{detail} 空闲",
        "{detail} is idle" => "{detail} 空闲",
        "no M owns it" => "没有 M",
        "For you: {detail}" => "等你：{detail}",
        "Stuck: {detail}" => "卡住：{detail}",
        "Waits for {detail}" => "等 {detail}",
        "Nothing to do yet" => "还没有要做的事",
        "{count} finished earlier" => "更早完成 {count} 条",
        "now" => "现在",
        "Conversation" => "对话",
        "Back to now" => "回到现在",
        "Zoom in" => "放大",
        "Zoom out" => "缩小",
        "↑↓ Row   Enter Open   ←→ Time   +- Zoom   0 Now   [ ] NS   Tab List" => {
            "↑↓ 选行   Enter 打开   ←→ 时间   +- 缩放   0 现在   [ ] 换 NS   Tab 列表"
        }
        "Answer" => "回答",
        "NMK requires Git 2.40 or newer. Install Git and retry." => {
            "NMK 需要 Git 2.40 或更高版本。请安装 Git 后重试。"
        }
        "NMK requires Git 2.40 or newer. Found {found}." => {
            "NMK 需要 Git 2.40 或更高版本，当前为 {found}。"
        }
        "Git did not answer within 10 s. Check the Git installation and retry." => {
            "Git 在 10 秒内没有响应。请检查 Git 安装后重试。"
        }
        "gsdv commits accepted changes as you: set user.name and user.email in git (git config --global user.name …), then confirm recovery in M." => {
            "gsdv 以你的身份提交已验收的变更：请先在 git 中设置 user.name 和 user.email（git config --global user.name …），再在 M 中确认恢复。"
        }
        "Store unreadable (file kept, nothing will be saved): {reason}" => {
            "store 无法读取（文件保持原样，本次不会保存任何内容）：{reason}"
        }
        "NMK ledger unreadable (file kept, NMK stays off): {reason}" => {
            "NMK 账本无法读取（文件保持原样，NMK 不运行）：{reason}"
        }
        "Awaiting reply" => "待确认",
        "Project document" => "项目文档",
        "Repository document" => "仓库文档",
        "The document changed since editing began" => "开始编辑后，文档已被改动",
        "Mark as merged" => "标为已合并",
        "Overview" => "概览",
        "New NS" => "新建 NS",
        "Rename NS…" => "重命名 NS…",
        "Rename…" => "重命名…",
        "Remove NS" => "移除 NS",
        "Remove NS {name}? Its documents, branches and conversations stay; a new NS of the same name brings all of it back." => {
            "移除 NS「{name}」？它的文档、分支和对话都留着；新建同名的 NS 就全回来。"
        }
        "Remove NS {name}? This stops {agents}. Its documents, branches and conversations stay; a new NS of the same name brings all of it back." => {
            "移除 NS「{name}」？{agents} 会停下。它的文档、分支和对话都留着；新建同名的 NS 就全回来。"
        }
        "NS ID (a-z, 0-9, -)" => "NS ID（a-z、0-9、-）",
        "Pending" => "待确认",
        "Finished" => "已完成",
        "Running N" => "活跃",
        "Open its terminal" => "打开它的终端",
        "Open the terminal of its N" => "打开 N 的终端",
        "Talk about it with an N of its own" => "开一个 N 谈它",
        "Nothing changed yet" => "还没有变更",
        "{asked} to confirm · {open} under way" => "待确认 {asked} · 在途变更 {open}",
        "Pending ({count})" => "待确认（{count}）",
        "Documents" => "文档",
        "Machines" => "机器",
        "Free" => "空闲",
        "Partly in use" => "占了一部分",
        "Whole machine in use" => "整台占用",
        "Out of use" => "停用",
        "Reading the machines..." => "正在读取机器…",
        "This workspace tests on this computer only" => "这个工作区只在本机测试，没有测试机",
        "How tests use machines is not settled yet" => "测试机怎么用还没定",
        "No machines registered" => "还没有登记机器",
        "Queue ({count})" => "排队（{count}）",
        "Queue ({count}), stopped" => "排队（{count}），已停",
        "Exclusive: {names}" => "独占：{names}",
        "Shared: {names}" => "共用：{names}",
        "the whole machine" => "整台机器",
        ", " => "、",
        "Confirm resume" => "确认恢复",
        "NMK paused by {detail}" => "NMK 已暂停（{detail}）",
        "Stalled" => "停摆",
        "Suspected spin" => "疑似空转",
        "Unclaimed work" => "有在途变更没人做",
        "Unread {count}" => "未读 {count}",
        "No N yet" => "还没有 N",
        "Inactive only ({count})" => "仅未激活（{count}）",
        "Running N only ({count})" => "仅活跃（{count}）",
        "Show finished ({count})" => "显示已完成（{count}）",
        "Show finished and removed ({count})" => "显示已完成和已移除（{count}）",
        "Show finished and unclaimed ({count})" => "显示已完成和没人认领的（{count}）",
        "Show finished, removed and unclaimed ({count})" => {
            "显示已完成、已移除和没人认领的（{count}）"
        }
        "Removed" => "已移除",
        "Unclaimed" => "没人认领",
        "Remove from the N list" => "从 N 列表移除",
        "Put back in the list" => "放回列表",
        "No M" => "没有 M",
        "No M yet" => "还没有 M",
        "Nothing pending" => "没有待确认",
        "Click an NS to open its main dialogue" => "点击 NS 打开它的主对话",
        "The main dialogue isn't running: Enter starts it" => "主对话没在运行，按 Enter 启动",
        "It isn't running: Enter starts it" => "没在运行，按 Enter 启动",
        "Right click for overview, role settings, new NS and pause" => {
            "右键打开菜单：概览、角色设置、新建 NS、暂停"
        }
        "Document" => "文档",
        "Details" => "说明",
        "Closed" => "已关闭",
        "Running" => "在跑",
        "Not running" => "未运行",
        "Stopped" => "已停",
        "Restart" => "重启",
        "Start" => "启动",
        "Stop" => "停止",
        "Main dialogue" => "主对话",
        "Main dialogue / N" => "主对话 / N",
        "waited {age}" => "已等 {age}",
        "{age} ago" => "{age}前",
        "<1 min" => "不到 1 分钟",
        "{n} min" => "{n} 分钟",
        "{n} h" => "{n} 小时",
        "{n} d" => "{n} 天",
        " and {count} in all" => " 等 {count} 项",
        "{count} items" => "{count} 项",
        "Confirm recovery" => "确认恢复",
        "Workspace paused" => "工作区已暂停",
        "Decision" => "待确认",
        "Review" => "待验收",
        "Open Agent" => "打开 Agent",
        "Needs confirmation" => "待确认",
        "Open Agent terminal" => "打开 Agent 终端",
        "Edit" => "编辑",
        "Full screen · Esc closes" => "全屏 · Esc 退出",
        "Editor" => "编辑",
        "Preview" => "预览",
        "Coordination" => "协同",
        "Blocked parts" => "阻塞",
        "Handoff" => "交接",
        "Not ready" => "未就绪",
        "Repository" => "仓库",
        "repository" => "仓库",
        "In flight" => "在途",
        "No spec" => "无 spec",
        "Unresolved references" => "未解析引用",
        "Name collision" => "仓库重名",
        "Coordination nodes" => "协同项",
        "Default branch" => "默认分支",
        "No default branch" => "未定默认分支",
        "No default branch: {repos}. Set it in gsdv: ask an N to run `gsdv nmk branch <repo> <branch>`." => {
            "未定默认分支：{repos}。在 gsdv 里设置：让 N 运行 `gsdv nmk branch <仓库> <分支>`。"
        }
        "Add Agent" => "添加 Agent",
        "Add a project directory to start an agent session or browse Markdown." => {
            "添加项目目录，即可启动 Agent 会话或浏览 Markdown。"
        }
        "Add agent tab..." => "添加 Agent 标签页…",
        "Add column + agent..." => "添加列和 Agent…",
        "Add row + agent..." => "添加行和 Agent…",
        "Add project..." => "新增项目…",
        "Add task..." => "新增任务…",
        "Add step..." => "新增步骤…",
        "Additional no_proxy" => "额外的 no_proxy 地址",
        "Agent / Provider" => "Agent / 提供方",
        "Agent type" => "Agent 类型",
        "Agent..." => "Agent…",
        "Agents" => "Agent 列表",
        "Apply" => "应用",
        "Browse" => "浏览",
        "Change directory..." => "切换目录…",
        "Changes to project overrides restart this project’s NMK sessions." => {
            "修改项目设置会重启本项目的 NMK 会话。"
        }
        "Close and delete this subagent?" => "关闭并删除这个子 Agent？",
        "Close column" => "关闭列",
        "Close this column and all subagents inside it?" => "关闭这一列及其中的所有子 Agent？",
        "Close this row and all subagents inside it?" => "关闭这一行及其中的所有子 Agent？",
        "Close workspace '{name}'?" => "关闭工作区“{name}”？",
        "Codex CLI default" => "Codex CLI 默认值",
        "Codex provider" => "Codex 提供方",
        "Collapse column" => "折叠此列",
        "Collapse other columns" => "折叠其他列",
        "Default" => "默认",
        "Delete folder" => "删除文件夹",
        "Delete this workflow step and its children?" => "删除此步骤及其子步骤？",
        "Delete workflow project '{name}' and all tasks?" => "删除工作流项目“{name}”及其全部任务？",
        "Delete workflow task '{name}'?" => "删除工作流任务“{name}”？",
        "Destroy Agent" => "移除 Agent",
        "Destroy this Workflow Agent association?" => "移除这个工作流 Agent 的关联？",
        "Discard pending item" => "放弃待发出项",
        "Equalize cols" => "等分列宽",
        "Equalize columns" => "等分列宽",
        "Equalize rows" => "等分行高",
        "Expand all Agent panes" => "展开所有 Agent 面板",
        "Font size" => "字号",
        "Global defaults · D inherits · next agent launch" => {
            "全局默认值 · D 表示继承 · 下次启动 Agent 生效"
        }
        "Layout" => "布局",
        "Mirror protocol" => "同步代理协议",
        "Model" => "模型",
        "Model provider" => "模型提供方",
        "Move agent" => "移动 Agent",
        "Move tab left" => "标签页左移",
        "Move tab right" => "标签页右移",
        "Move tab to head" => "标签页移至最前",
        "Move tab to tail" => "标签页移至最后",
        "Move to left column" => "移到左列",
        "Move to right column" => "移到右列",
        "NMK Settings" => "NMK 设置",
        "NMK Settings…" => "NMK 设置…",
        "Network Proxy" => "网络代理",
        "New session" => "新会话",
        "No recent Helix targets" => "暂无最近的 Helix 目标",
        "Off" => "关",
        "On" => "开",
        "Open" => "打开",
        "Question" => "问题",
        "(recommended: {choice})" => "（推荐：{choice}）",
        "(recommended)" => "（推荐）",
        "Options" => "选项",
        "[detail]" => "[详情]",
        "Document changes" => "文档变更",
        "{added} chars" => "{added} 字",
        "you typed {said} chars → {change}, steps added {steps}" => {
            "你说了 {said} 字 → {change}，新增 step {steps}"
        }
        "No document changes" => "还没有文档变更",
        "Docs" => "文档",
        "Reading the change…" => "正在读取改动…",
        "No text changed in this commit" => "这次提交没有文本改动",
        "Replies" => "待确认",
        "No questions for you" => "没有要你回答的问题",
        "Waiting for a K" => "等派工",
        "Developing" => "开发中",
        "in talk " => "在谈 ",
        "Inactive" => "未激活",
        "No acceptance case" => "缺验收 case",
        "No joint acceptance case" => "缺联合验收的 case",
        "Joint acceptance" => "联合验收",
        "Joint, after {steps}" => "联合验收，等 {steps}",
        "Active" => "已激活",
        "Begin" => "开始做",
        "Not now" => "先不做",
        "Verifying" => "验证中",
        "Being accepted" => "验收中",
        "Landing" => "合入中",
        "Waiting to land" => "等合入",
        "[Change]" => "[改]",
        "Change" => "改",
        "Tell {node}: " => "对 {node} 说：",
        "Save changes before quitting?" => "退出前保存修改？",
        "Waiting for {detail}" => "等 {detail}",
        "Moving" => "在动",
        "Stuck" => "卡住",
        "Unattended" => "没人管",
        "working" => "正在做",
        "working on {detail}" => "在做 {detail}",
        "idle" => "闲着",
        "waiting on it" => "等它",
        "waiting for {detail}" => "在等 {detail}",
        "held" => "受阻",
        "waiting for a worktree" => "等 worktree",
        "not running" => "没在运行",
        "nobody on it" => "没人在做",
        ", {count} more" => "，另 {count} 个",
        "none" => "无",
        "K: {detail}" => "K：{detail}",
        "N: {detail}" => "N：{detail}",
        "Waits for: {detail}" => "在等：{detail}",
        "Blocks: {detail}" => "挡住：{detail}",
        "Waiting for an intent" => "等意图",
        "Held: {detail}" => "受阻：{detail}",
        "Failed: {detail}" => "失败：{detail}",
        "Landed" => "已合入",
        "Cancelled" => "已取消",
        "blocks {count}" => "挡住 {count} 个",
        "{label} stopped by the breaker" => "{label} 已被熔断停止",
        "{label} is not running" => "{label} 没在运行",
        "{label}: nobody is working on its change" => "{label} 的变更没人在做",
        "{label} provider keeps failing" => "{label} 的 provider 连续失败",
        "Work stalled: nothing has moved for {age}" => "工作停滞：已 {age} 没有任何进展",
        "{count} message" | "{count} messages" => "{count} 封信",
        "{count} change" | "{count} changes" => "{count} 项变更",
        "blocks {what}" => "挡住 {what}",
        "[Restart]" => "[重启]",
        "Pomodoro Settings" => "番茄钟设置",
        "Proxy URL" => "代理地址",
        "Remove registration" => "取消登记",
        "Rename agent..." => "重命名 Agent…",
        "Rename subagent..." => "重命名子 Agent…",
        "Restart this Agent and resume its session?" => "重启此 Agent 并继续会话？",
        "Restart this Agent with a new session?" => "重启此 Agent 并开始新会话？",
        "Resume session" => "继续会话",
        "Scan sub-workflows" => "扫描子工作流",
        "Session ID" => "会话 ID",
        "Set Code work-dir..." => "设置代码目录…",
        "Set model provider..." => "设置模型提供方…",
        "Set model..." => "设置模型…",
        "Set work-dir..." => "设置工作目录…",
        "Switch agent and resume its previous session if available?" => {
            "切换 Agent，并在已有会话可用时继续？"
        }
        "Switching Agent type starts a new session." => "切换 Agent 类型将开始新会话。",
        "TITLE" => "标题",
        "Value" => "值",
        "Warning %" => "提醒阈值（%）",
        "Work-dir" => "工作目录",
        "Tab: Next    Space: Choose    Click a heading to set all" => {
            "Tab 下一项    空格选择    点击列头批量设置"
        }
        "Set {column} for all applicable roles" => "为所有适用角色设置{column}",
        "subagent name" => "子 Agent 名称",
        "Provider" => "提供方",
        "Exit Markdown" => "退出 Markdown",
        "Repo" => "仓库",
        "Quick actions" => "快捷操作",
        "Collapse sidebar" => "折叠侧栏",
        "Expand sidebar" => "展开侧栏",
        "Focus" => "专注",
        "Project" => "项目",
        "Task" => "任务",
        "Step" => "步骤",
        "[Exit]" => "[退出]",
        "[x] Rank" => "[x] 等级",
        "[ ] Rank" => "[ ] 等级",
        "Dir" => "目录",
        "POMODORO" => "番茄钟",
        "STATUS" => "状态",
        "DISABLED" => "已禁用",
        "REMAIN" => "剩余",
        "Warn at remaining" => "剩余提醒",
        "[Disable]" => "[禁用]",
        "[Enable] " => "[启用]",
        "[Work W]" => "[工作 W]",
        "[Rest R]" => "[休息 R]",
        "[Settings S]" => "[设置 S]",
        "Esc close" => "Esc 关闭",
        "REST COMPLETE" => "休息结束",
        "Esc · return to work" => "Esc · 返回工作",
        "[Pomodoro off]" => "[番茄钟已关]",
        "WORK" => "工作",
        "QUIET" => "等待空闲",
        "REST" => "休息",
        "READY" => "就绪",
        "RETURN" => "返回工作",
        "Version {version}" => "版本 {version}",
        "egui desktop" => "egui 桌面版",
        "Single-process egui workspace for Markdown projects, embedded agents, and terminal surfaces." => {
            "使用 egui 开发的单进程桌面工作区，支持 Markdown 项目、嵌入式 Agent 和终端。"
        }
        "Rail, outline tree, Markdown editor, rendered preview, embedded Agent, and workspace terminal." => {
            "工作区侧栏、大纲树、Markdown 编辑与预览、嵌入式 Agent 和终端。"
        }
        "Runtime" => "运行环境",
        "Single-process eframe app with direct alacritty_terminal embedded child processes." => {
            "单进程 eframe 应用，通过 alacritty_terminal 嵌入子进程。"
        }
        "Graphics" => "图形",
        "adapter not selected yet" => "尚未选择显卡",
        "Storage" => "存储",
        "Workspace metadata and UI state are persisted under ~/.gsdv/store." => {
            "工作区元数据和界面状态保存在 ~/.gsdv/store。"
        }
        "Design" => "设计",
        "Open-source licenses" => "开源许可",
        "Formulas and TikZ pictures use these bundled TeX files and fonts." => {
            "公式和 TikZ 图使用以下内置的 TeX 文件和字体。"
        }
        "Light desktop workspace, dense navigation, shallow borders, and keyboard-first routing." => {
            "浅色桌面工作区，提供紧凑导航、细边框和键盘操作。"
        }
        "Image Gallery" => "图片库",
        "Project key" => "项目标识",
        "Task key" => "任务标识",
        "Step title" => "步骤标题",
        "Description" => "描述",
        "Change Workspace Directory" => "切换工作区目录",
        "Starting Agent..." => "正在启动 Agent…",
        "Path" => "路径",
        "[Confirm]" => "[确认]",
        "[Cancel]" => "[取消]",
        "[Submit]" => "[提交]",
        "[Submit to all NS]" => "[批量提交]",
        "Tab: Next  ↑↓: Choose" => "Tab 下一项  ↑↓ 选择",
        "Tab: Next" => "Tab 下一项",
        "↑↓: Choose" => "↑↓ 选择",
        "Enter: Submit  Esc: Cancel" => "Enter 提交  Esc 取消",
        "Other..." => "其他…",
        "Unsaved Markdown" => "Markdown 尚未保存",
        "Save changes before switching?" => "切换前保存修改？",
        "[Save]" => "[保存]",
        "[Discard]" => "[放弃]",
        "No file" => "无文件",
        "no workspace" => "无工作区",
        "[md]-Unsaved" => "[md]-未保存",
        "[md]-Saved" => "[md]-已保存",
        "[memo]-Error" => "[memo]-错误",
        "[memo]-Saved" => "[memo]-已保存",
        "WORKSPACES" => "工作区",
        "New Workspace" => "新建工作区",
        "New workspace" => "新建工作区",
        "Open workspace" => "打开工作区",
        "Home Root" => "主目录",
        "Workspace Root" => "当前工作区",
        "File system" => "文件系统",
        "Root" => "根目录",
        "Folder" => "文件夹",
        "Loading..." => "加载中…",
        "No Markdown here" => "这里没有 Markdown",
        "Close workspace" => "关闭工作区",
        "Focus workspace" => "聚焦工作区",
        "Unfocus workspace" => "取消聚焦工作区",
        "Show focused workspaces only" => "仅显示聚焦工作区",
        "Spotlight mode" => "专注模式",
        "Spotlight rank mode" => "等级模式",
        "Exit spotlight mode" => "退出专注模式",
        "No spotlight agents" => "暂无专注 Agent",
        "Change workspace directory" => "切换工作区目录",
        "Outline" => "大纲",
        "Work-flow" => "工作流",
        "No favorites" => "暂无收藏",
        "Loading workflow..." => "正在加载工作流...",
        "No workflow projects" => "暂无工作流项目",
        "Workflow path copied" => "工作流路径已复制",
        "Workflow" => "工作流",
        "Copy path" => "复制路径",
        "Open project" => "打开项目",
        "Open root.md" => "打开 root.md",
        "Rename project" => "重命名项目",
        "Add project" => "新增项目",
        "Add task" => "新增 task",
        "Delete project" => "删除项目",
        "Rename task" => "重命名 task",
        "Add step" => "新增 step",
        "Delete task" => "删除 task",
        "Rename step" => "重命名 step",
        "Merge steps" => "合并 step",
        "Delete step" => "删除 step",
        "Select a workflow task." => "选择一个工作流 task。",
        "Select a workflow step to edit." => "选择一个工作流 step 进行编辑。",
        "No active workspace." => "当前没有活动工作区。",
        "No steps" => "暂无 step",
        "Notifications" => "通知",
        "{count} lines" => "{count} 行",
        "Clear" => "清空",
        "No notifications" => "暂无通知",
        "Memo" => "备忘",
        "Open a workspace" => "打开一个工作区",
        "Add" => "添加",
        "Recent Markdown" => "最近 Markdown",
        "Unsaved Changes" => "未保存更改",
        "Unsaved Workflow" => "未保存工作流",
        "New Workflow Project" => "新建工作流项目",
        "New Workflow Task" => "新建工作流 Task",
        "New Workflow Step" => "新建工作流 Step",
        "Rename Workflow" => "重命名工作流",
        "Merge Workflow Steps" => "合并工作流 Step",
        "Confirm Workflow Delete" => "确认删除工作流",
        "Create Markdown" => "新建 Markdown",
        "Create Folder" => "新建文件夹",
        "Rename" => "重命名",
        "Confirm Delete" => "确认删除",
        "Close Workspace" => "关闭工作区",
        "Change Workspace Directory Failed" => "切换工作区目录失败",
        "Add Subagent" => "添加子 Agent",
        "Close Subagent" => "关闭子 Agent",
        "Close Agent Column" => "关闭 Agent 列",
        "Close Agent Row" => "关闭 Agent 行",
        "Restart Agent" => "重启 Agent",
        "Switch Agent" => "切换 Agent",
        "Switch Theme" => "切换主题",
        "Agent Exited" => "Agent 已退出",
        "Help" => "帮助",
        "Settings" => "设置",
        "About gsdv" => "关于 gsdv",
        "You have unsaved changes" => "你有未保存更改",
        "Save before switching files, discard edits, or stay on the current file." => {
            "切换文件前保存、丢弃编辑，或留在当前文件。"
        }
        "You have unsaved workflow changes" => "你有未保存的工作流更改",
        "Save both panes before switching, discard edits, or stay here." => {
            "切换前保存两个编辑区、丢弃编辑，或留在这里。"
        }
        "Discard" => "丢弃",
        "Save" => "保存",
        "Save to all NS" => "批量保存",
        "New workflow task" => "新建工作流 task",
        "New workflow step" => "新建工作流 step",
        "Merge workflow steps" => "合并工作流 step",
        "Merge" => "合并",
        "Rename workflow project" => "重命名工作流项目",
        "Rename workflow task" => "重命名工作流 task",
        "Rename workflow step" => "重命名工作流 step",
        "Delete workflow item?" => "删除工作流项？",
        "Create New Markdown File" => "新建 Markdown 文件",
        "Create New Folder" => "新建文件夹",
        "Enter a single file or folder name." => "请输入单个文件或文件夹名称。",
        "Delete markdown file?" => "删除 Markdown 文件？",
        "Delete folder?" => "删除文件夹？",
        "Deleted item" => "项目已删除",
        "Delete Failed" => "删除失败",
        "Cannot delete an outline root." => "不能删除 outline 根目录。",
        "Close workspace?" => "关闭工作区？",
        "This removes the workspace from gsdv and deletes its workspace memo file under ~/.gsdv/workspaces/<workspace-hash>/memo.md. The project directory itself is not deleted." => {
            "这会从 gsdv 移除该工作区，并删除 ~/.gsdv/workspaces/<workspace-hash>/memo.md 下的工作区备忘文件。项目目录本身不会被删除。"
        }
        "Name" => "名称",
        "Common" => "常用",
        "Location" => "位置",
        "New name" => "新名称",
        "Current path" => "当前路径",
        "PROJECT" => "PROJECT",
        "TASK" => "TASK",
        "KEY" => "KEY",
        "DESC" => "DESC",
        "CURRENT" => "CURRENT",
        "Create" => "创建",
        "Delete" => "删除",
        "New subagent" => "新建子 Agent",
        "NAME" => "名称",
        "AGENT TYPE" => "AGENT 类型",
        "SESSION ID (OPTIONAL)" => "SESSION ID（可选）",
        "resume an existing session" => "恢复已有 session",
        "Restart agent?" => "重启 Agent？",
        "Resume keeps the stored session id. New clears the stored session and starts fresh." => {
            "Resume 保留已保存的 session id。New 会清空 session 并重新开始。"
        }
        "Restart New" => "新会话重启",
        "Restart Resume" => "续接重启",
        "Switch agent?" => "切换 Agent？",
        "Switching agent type clears this workspace's stored session id and starts a new session." => {
            "切换 Agent 类型会清空该工作区保存的 session id，并启动新会话。"
        }
        "Switch" => "切换",
        "Switch theme?" => "切换主题？",
        "The active agent will gracefully exit, then resume so it can reload terminal colors for {mode} mode." => {
            "当前 Agent 会先正常退出再恢复，以便重新加载 {mode} 模式的终端颜色。"
        }
        "Agent exited abnormally" => "Agent 异常退出",
        "The embedded agent process ended with {status}. You can try the same command outside gsdv to inspect the failure." => {
            "嵌入的 Agent 进程以 {status} 结束。你可以在 gsdv 外执行同一命令排查失败原因。"
        }
        "Command" => "命令",
        "If you confirm, gsdv will start this workspace's agent again without resume. Cancel leaves the terminal as-is." => {
            "确认后，gsdv 会不带 resume 重新启动此工作区的 Agent。取消则保持终端现状。"
        }
        "Start Without Resume" => "不续接启动",
        "Theme" => "主题",
        "Light" => "浅色",
        "Dark" => "深色",
        "Terminal backend" => "终端后端",
        "Workspace persistence" => "工作区持久化",
        "Agent status" => "Agent 状态",
        "Interface language" => "界面语言",
        "New workspace agent" => "新工作区 Agent",
        "General" => "通用",
        "Max FPS" => "最大 FPS",
        "Caps application-scheduled repaint requests." => "限制应用主动请求重绘的频率。",
        "Agent" => "Agent",
        "Md" => "Markdown",
        "Add row" => "添加行",
        "Add col" => "添加列",
        "Close row" => "关闭行",
        "Close col" => "关闭列",
        "Close subagent" => "关闭子 Agent",
        "Collapse col" => "折叠列",
        "Collapse other cols" => "折叠其他列",
        "Collapse row" => "折叠行",
        "Collapse other rows" => "折叠其他行",
        "Move to left col" => "移动到左侧列",
        "Move to right col" => "移动到右侧列",
        "Move to upper row" => "移动到上方行",
        "Move to lower row" => "移动到下方行",
        "Close Agent column?" => "关闭 Agent 列？",
        "Close subagent?" => "关闭子 Agent？",
        "Close Agent row?" => "关闭 Agent 行？",
        "Close Column" => "关闭列",
        "Close Row" => "关闭行",
        "This closes the column and deletes {count} agent(s) in it." => {
            "这会关闭该列，并删除其中 {count} 个 Agent。"
        }
        "This closes the subagent and deletes its session state." => {
            "这会关闭该子 Agent，并删除它的会话状态。"
        }
        "This closes the row and deletes {count} agent(s) in it." => {
            "这会关闭该行，并删除其中 {count} 个 Agent。"
        }
        "No agent tab." => "没有 Agent 标签。",
        "Auto go after idle minutes" => "空闲后自动 go 的分钟数",
        "Sends go once when a Busy agent has no new output." => {
            "当 Busy 状态 Agent 没有新输出时自动发送一次 go。"
        }
        "Quick replies" => "快捷回复",
        "New quick reply" => "新快捷回复",
        "Add quick reply" => "添加快捷回复",
        "Quick reply" => "快捷回复",
        "Shown in the Agent right-click menu and under TUI agent terminals." => {
            "显示在 Agent 右键菜单和 TUI Agent 终端下方。"
        }
        "Remote server" => "远程服务",
        "Enable remote server" => "启用远程服务",
        "Listens for the built-in remote HTTP and WebSocket API." => {
            "监听内置远程 HTTP 和 WebSocket API。"
        }
        "Listen address" => "监听地址",
        "Port" => "端口",
        "Plugins" => "插件",
        "Plugins (pages, sites, pets, sound, video…)" => "插件（网页、建站、宠物、声音、视频…）",
        "openai-docs (OpenAI documentation)" => "openai-docs（查 OpenAI 文档）",
        "skill-creator (write skills)" => "skill-creator（写技能）",
        "skill-installer (install skills)" => "skill-installer（装技能）",
        "imagegen (generate images)" => "imagegen（生成图片）",
        "imagegen only" => "只留 imagegen",
        "Tell Codex what each skill is for" => "把技能简介发给 Codex",
        "Skill texts" => "发技能简介",
        "[Save, imagegen only]" => "[保存，只留 imagegen]",
        "Edits Codex's config.toml, for new chats." => {
            "改的是 Codex 的 config.toml，新开的对话生效。"
        }
        "Web page" => "网页",
        "empty: no login" => "留空不用登录",
        "Web password" => "网页密码",
        "Changes restart the listener after Settings events are processed." => {
            "修改后会在 Settings 事件处理阶段重启监听。"
        }
        "Remote server stopped" => "远程服务已停止",
        "Remote server listening on {address}" => "远程服务正在监听 {address}",
        "Remote server failed: {error}" => "远程服务失败：{error}",
        "Pomodoro" => "番茄钟",
        "Enable pomodoro" => "启用番茄钟",
        "Work minutes" => "工作分钟",
        "Rest minutes" => "休息分钟",
        "Warning remaining percent" => "剩余百分比提醒",
        "Rest shows a pixel cat; state resets when gsdv restarts." => {
            "休息时显示像素猫；重启 gsdv 后状态会重置。"
        }
        "Fonts" => "字体",
        "Default fonts" => "默认字体",
        "Terminal" => "终端",
        "Markdown editor" => "Markdown 编辑器",
        "Fallback font" => "备用字体",
        "Network proxy" => "网络代理",
        "Enable proxy" => "启用代理",
        "Disable this switch to keep proxy values saved without injecting them." => {
            "关闭这个开关可以保留代理配置，但不注入到进程。"
        }
        "HTTP / HTTPS / SOCKS proxy" => "HTTP / HTTPS / SOCKS 代理",
        "Proxy is disabled; proxy and no_proxy values are saved but not injected." => {
            "代理已停用；proxy 和 no_proxy 会保存，但不会注入。"
        }
        "Generate paired HTTP/SOCKS env vars" => "生成配对的 HTTP/SOCKS 环境变量",
        "When enabled, http:// also sets all_proxy=socks5://..., and socks5:// also sets http_proxy/https_proxy=http://...." => {
            "启用后，http:// 会同时设置 all_proxy=socks5://...，socks5:// 会同时设置 http_proxy/https_proxy=http://...。"
        }
        "Additional no_proxy entries" => "额外 no_proxy 条目",
        "Built in, always included" => "内置且始终包含",
        "Effective no_proxy" => "实际 no_proxy",
        "Proxy changes are saved. Close Settings to restart open terminals, agents, and Helix sessions immediately." => {
            "代理改动已保存。关闭设置后会立即重启已打开的终端、Agent 和 Helix 会话。"
        }
        "Proxy changes apply when terminal-backed sessions start." => {
            "代理改动会在终端后端会话启动时生效。"
        }
        "Waiting" => "等待中",
        "About" => "关于",
        "{shortcut} opens this panel. Esc closes it." => "{shortcut} 打开此面板，Esc 关闭。",
        "Current" => "当前",
        "or" => "或",
        "Global" => "全局",
        "Whole app" => "整个应用",
        "Show keyboard help" => "显示键盘帮助",
        "Available from every workspace surface" => "所有工作区界面可用",
        "Add workspace" => "添加工作区",
        "When text fields are not focused" => "文本框未聚焦时",
        "Open settings" => "打开设置",
        "Capture an egui screenshot" => "截取 egui 屏幕",
        "Toggle notifications" => "切换通知",
        "Global output drawer" => "全局输出抽屉",
        "Remove all notification lines" => "清空所有通知行",
        "Notification drawer" => "通知抽屉",
        "Workspace" => "工作区",
        "Rail, outline, and center tabs" => "侧栏、大纲和中间标签",
        "Switch Busy workspace" => "切换 Busy 工作区",
        "Workspace rail" => "工作区侧栏",
        "Switch non-Busy workspace" => "切换非 Busy 工作区",
        "Select main agent" => "选择主 Agent",
        "Select first subagent" => "选择第一个子 Agent",
        "Select second subagent" => "选择第二个子 Agent",
        "Workspace center" => "工作区中间区域",
        "Paste recent Markdown diffs to Agent" => "将最近 Markdown diff 粘贴给 Agent",
        "Toggle recent Helix targets" => "切换最近 Helix 目标",
        "Workspace and terminal drawer" => "工作区和终端抽屉",
        "Toggle outline and Work-flow" => "切换大纲和 Work-flow",
        "Toggle extra tools" => "切换额外工具",
        "Agent center" => "Agent 中间区域",
        "Toggle Agent and Markdown" => "切换 Agent 和 Markdown",
        "Open files, folders, tabs, and rail entries" => "打开文件、文件夹、标签和侧栏项",
        "Left rail and outline panel" => "左侧栏和大纲面板",
        "Open file and folder actions" => "打开文件和文件夹操作",
        "Outline panel" => "大纲面板",
        "Markdown" => "Markdown",
        "Editor and preview" => "编辑器和预览",
        "Save active Markdown document" => "保存当前 Markdown 文档",
        "Toggle editor and preview" => "切换编辑器和预览",
        "Markdown surface" => "Markdown 界面",
        "Switch between preview and editor" => "在预览和编辑器之间切换",
        "Scroll the rendered preview" => "滚动渲染预览",
        "Preview panel" => "预览面板",
        "Return to the last Markdown mode" => "返回上次 Markdown 模式",
        "Open recent Markdown outline" => "打开最近 Markdown 大纲",
        "Center tabs" => "中间标签",
        "Embedded terminal surfaces" => "嵌入式终端界面",
        "Toggle workspace terminal drawer" => "切换工作区终端抽屉",
        "Workspace route" => "工作区路由",
        "Send current Helix file line to Agent" => "发送当前 Helix 文件行到 Agent",
        "Helix drawer" => "Helix 抽屉",
        "Open terminal file line in Helix" => "在 Helix 中打开终端文件行",
        "Agent terminal output" => "Agent 终端输出",
        "Send input to the active terminal process" => "发送输入到活动终端进程",
        "Agent, workspace terminal, Helix drawer" => "Agent、工作区终端、Helix 抽屉",
        "Check that the configured shell or Codex command is available." => {
            "检查已配置的 shell 或 Codex 命令是否可用。"
        }
        "Check that the configured shell is available." => "检查已配置的 shell 是否可用。",
        "Check that the Helix executable `hx` is available." => {
            "检查 Helix 可执行文件 `hx` 是否可用。"
        }
        "Starting Agent terminal..." => "正在启动 Agent 终端...",
        "Starting workspace terminal..." => "正在启动工作区终端...",
        "Starting Helix..." => "正在启动 Helix...",
        "Agent terminal failed to start" => "Agent 终端启动失败",
        "Workspace terminal failed to start" => "工作区终端启动失败",
        "Helix failed to start" => "Helix 启动失败",
        "No backend error was reported." => "后端没有返回错误信息。",
        "Retry" => "重试",
        "Open keyboard help" => "打开键盘帮助",
        "Rest" => "休息",
        "Start rest now" => "立即开始休息",
        "Pomodoro is disabled in settings" => "番茄钟已在设置中禁用",
        "Work" => "工作",
        "Reset" => "重置",
        "Start work now" => "立即开始工作",
        "Reset work timer" => "重置工作计时",
        "Work ended, resting for {minutes} minutes" => "工作结束，进入休息 {minutes} 分钟",
        "Quiet now, continue resting" => "已安静，继续休息",
        "Rest ended, press any key to start work" => "休息结束，等待任意输入开始工作",
        "Working for {minutes} minutes" => "进入工作 {minutes} 分钟",
        "Input detected, waiting for quiet to continue rest" => "检测到输入，等待安静后继续休息",
        "Input detected, returning to work" => "检测到输入，准备回到工作",
        "Resting {time}" => "休息中 {time}",
        "No document selected" => "未选择文档",
        "Select a markdown file to preview rendered content." => {
            "选择一个 Markdown 文件以预览渲染内容。"
        }
        "Select a markdown file to start editing." => "选择一个 Markdown 文件开始编辑。",
        "No headings" => "暂无标题",
        "No recently viewed Markdown" => "暂无最近查看的 Markdown",
        "New markdown" => "新建 Markdown",
        "New folder" => "新建文件夹",
        "Attach directory" => "附加目录",
        "Remove attached directory" => "移除附加目录",
        "Directory not found" => "目录不存在",
        "Directory already attached" => "目录已附加",
        "Reveal in Finder" => "在 Finder 中显示",
        "Copy absolute path" => "复制绝对路径",
        "Copy relative path" => "复制相对路径",
        "Refresh" => "刷新",
        "NMK overview" => "NMK 全局视图",
        "Unfavorite" => "取消收藏",
        "Favorite" => "收藏",
        "Open in Editor" => "在编辑器中打开",
        "Open in Preview" => "在预览中打开",
        "Delete markdown" => "删除 Markdown",
        "Show outline" => "显示大纲",
        "Hide outline" => "隐藏大纲",
        "Copy session ID" => "复制 session ID",
        "Copy session ID (after chat)" => "复制 session ID（对话后）",
        "Start agent" => "开启 Agent",
        "Start scheduling" => "开始调度",
        "Schedule all unfinished steps" => "开始调度所有未完成步骤",
        "Already active" => "进行中",
        "Queued" => "已排队",
        "Stop agent" => "停止 Agent",
        "Spotlight registration" => "专注登记",
        "Spotlight level 1" => "等级 1",
        "Spotlight level 2" => "等级 2",
        "Spotlight level 3" => "等级 3",
        "Remove spotlight registration" => "取消登记",
        "Collapse spotlight sidebar" => "收起专注侧栏",
        "Expand spotlight sidebar" => "展开专注侧栏",
        "Agent is stopped." => "Agent 已停止。",
        "Agent is stopped. Right-click → Start agent" => "Agent 已停止。右键 → 开启 Agent",
        "Restart agent" => "重启 Agent",
        "Switch agent" => "切换 Agent",
        "Set model" => "设置模型",
        "Set model provider" => "设置模型供应方",
        "Set work-dir" => "设置 work-dir",
        "Set Code work-dir" => "设置 Code work-dir",
        "Rename subagent" => "重命名子 Agent",
        "Effort" => "推理强度",
        "Default effort" => "默认强度",
        "Fast mode" => "Fast 模式",
        "Default fast mode" => "默认 Fast 模式",
        "Agent model" => "Agent 模型",
        "Agent model provider" => "Agent 模型供应方",
        "Agent work-dir" => "Agent work-dir",
        "Code work-dir" => "Code work-dir",
        "None" => "无",
        "Choose..." => "选择...",
        "MODEL (OPTIONAL)" => "模型（可选）",
        "MODEL PROVIDER (OPTIONAL)" => "模型供应方（可选）",
        "WORK-DIR (OPTIONAL)" => "work-dir（可选）",
        "CODE WORK-DIR (OPTIONAL)" => "Code work-dir（可选）",
        "EFFORT (OPTIONAL)" => "推理强度（可选）",
        "FAST MODE (OPTIONAL)" => "Fast 模式（可选）",
        "empty uses global default" => "留空使用全局默认",
        "empty passes no -c model_provider" => "留空则不传 -c model_provider",
        "empty uses workspace root" => "留空使用 workspace root",
        "extra path lookup for Code" => "Code 的额外路径查找目录",
        "Agent model set" => "Agent 模型已设置",
        "Agent model override cleared" => "Agent 模型覆盖已清除",
        "Agent model provider set" => "Agent 模型供应方已设置",
        "Agent model provider override cleared" => "Agent 模型供应方覆盖已清除",
        "Agent work-dir set" => "Agent work-dir 已设置",
        "Agent work-dir override cleared" => "Agent work-dir 覆盖已清除",
        "Code work-dir set" => "Code work-dir 已设置",
        "Code work-dir override cleared" => "Code work-dir 覆盖已清除",
        "Agent effort set" => "Agent 推理强度已设置",
        "Agent effort override cleared" => "Agent 推理强度覆盖已清除",
        "Agent fast mode set" => "Agent Fast 模式已设置",
        "Agent fast mode override cleared" => "Agent Fast 模式覆盖已清除",
        "Move to workspace" => "移动到工作区",
        "No other workspace" => "没有其它工作区",
        "Move left" => "左移",
        "Move right" => "右移",
        "Move to head" => "移到开头",
        "Move to tail" => "移到末尾",
        "Saved markdown file" => "Markdown 文件已保存",
        "Save failed" => "保存失败",
        "No recent Markdown diffs" => "暂无最近 Markdown diff",
        "Markdown diffs pasted to Agent" => "Markdown diff 已粘贴到 Agent",
        "Agent not ready; Markdown diffs copied" => "Agent 未就绪；Markdown diff 已复制",
        "Helix executable `hx` was not found" => "未找到 Helix 可执行文件 `hx`",
        "Created markdown file" => "Markdown 文件已创建",
        "Created folder" => "文件夹已创建",
        "Renamed item" => "项目已重命名",
        "Copied absolute path" => "绝对路径已复制",
        "Copied relative path" => "相对路径已复制",
        "Outline favorites only" => "仅显示收藏",
        "Outline all files" => "显示全部文件",
        "Favorite added" => "已添加收藏",
        "Favorite removed" => "已取消收藏",
        "No recent Markdown files" => "暂无最近 Markdown 文件",
        "Workflow step not found" => "未找到工作流 step",
        "Workflow saved" => "工作流已保存",
        "Workflow save failed" => "工作流保存失败",
        "New workflow project" => "新建工作流项目",
        "Create root.md" => "创建 root.md",
        "Workflow updated" => "工作流已更新",
        "Workflow Update Failed" => "工作流更新失败",
        "Agent will restart to apply the theme" => "Agent 将重启以应用主题",
        "Agent restarted with resume" => "Agent 已续接重启",
        "Agent restarted with a new session" => "Agent 已用新会话重启",
        "No session to resume — started a new session" => "没有可续接的会话，已用新会话启动",
        "Agent resumed after theme switch" => "主题切换后 Agent 已恢复",
        "Restarted {count} terminal-backed session(s) for proxy changes" => {
            "已为代理变更重启 {count} 个终端后端会话"
        }
        "Switched agent to {kind}" => "已切换 Agent 到 {kind}",
        "Session ID copied" => "Session ID 已复制",
        "Selection copied" => "选中的文字已复制",
        "Could not copy through tmux" => "没能经 tmux 复制",
        "Copied and pasted to agent" => "已复制并粘贴到 Agent",
        "Copied, but agent terminal is unavailable" => "已复制，但 Agent 终端不可用",
        "Confirm" => "确认",
        "Back" => "返回",
        "Add Workspace Failed" => "添加工作区失败",
        "Closing workspace..." => "正在关闭工作区...",
        "Close Workspace Failed" => "关闭工作区失败",
        "Subagent already exists in target workspace" => "目标工作区已存在该子 Agent",
        "Screenshot failed: {error}" => "截图失败：{error}",
        "Reveal Failed" => "显示失败",
        "Create Markdown Failed" => "新建 Markdown 失败",
        "Create Folder Failed" => "新建文件夹失败",
        "Rename Failed" => "重命名失败",
        "Failed to open browser: {error}" => "打开浏览器失败：{error}",
        "Cannot resolve parent directory." => "无法解析父目录。",
        "Toggle light/dark mode" => "切换浅色/深色模式",
        "Extra tools scan failed" => "外置工具扫描失败",
        "No scripts" => "暂无脚本",
        "processing..." => "处理中...",
        "loading..." => "加载中...",
        "value must be true or false" => "值必须是 true 或 false",
        "input" => "输入",
        "Interrupt" => "中断",
        "global" => "全局",
        "workspace" => "工作区",
        "Automatic" => "自动",
        "Use default" => "使用默认",
        "System font" => "系统字体",
        "Monospace" => "等宽",
        "Proportional" => "比例",
        "System fonts" => "系统字体",
        "No matching system fonts" => "没有匹配的系统字体",
        "filter fonts" => "筛选字体",
        "filter fallback fonts" => "筛选备用字体",
        "Close" => "关闭",
        "Pause workspace" => "暂停工作区",
        "Cancel" => "取消",
        "OK" => "确定",
        "NMK paused by you" => "NMK 已手动暂停",
        "Every M and K is stopped; nothing lands and no test starts" => {
            "M 和 K 都停了，不合入、不开测"
        }
        "Pause this workspace? Every M and its K stop now, nothing lands and no test starts until you confirm the resume; a test already on a machine finishes." => {
            "暂停这个工作区？所有 M 和它的 K 马上停下，不再合入、不再开测，直到你点「确认恢复」；已经在机器上跑的测试跑完为止。"
        }
        "Role settings" => "角色设置",
        "Save and restart {agents} now?" => "保存并立刻重启 {agents}？",
        "Save and restart {agents} now? New session for {fresh}: the conversation does not go on." => {
            "保存并立刻重启 {agents}？其中 {fresh} 换成新会话，原来的对话不再继续。"
        }
        "New session…" => "新会话…",
        "Restart {id}? Its K stop with it; it brings back those on its open changes ({changes})." => {
            "重启 {id}？它的 K 会一起停；恢复后它把在途变更（{changes}）的 K 重新拉起来。"
        }
        "Start {id} over in a new session? This conversation is not resumed again, its K stop with it; the new session gets its open changes ({changes}) as a Resume mail." => {
            "让 {id} 用新会话重新开始？现在的对话不再恢复，它的 K 会一起停；新会话会收到列出在途变更（{changes}）的[恢复]信。"
        }
        "Start {id} over in a new session? This conversation is not resumed again." => {
            "让 {id} 用新会话重新开始？现在的对话不再恢复。"
        }
        "Stop {id}? Its K stop with it, and nobody works on its open changes ({changes}) until it starts again." => {
            "停掉 {id}？它的 K 会一起停；再次启动之前，在途变更（{changes}）没人做。"
        }
        "just now" => "刚刚",
        "{count} min ago" => "{count} 分钟前",
        "{count} h ago" => "{count} 小时前",
        "{count} d ago" => "{count} 天前",
        "Saving restarts the running agents it concerns, after asking" => {
            "保存后，受影响的运行中 agent 会重启（先问你）"
        }
        "Inherit" => "继承",
        "Inherit ({value})" => "继承（{value}）",
        "empty inherits" => "留空则继承",
        "Global defaults" => "全局默认",
        "Claude provider" => "Claude 供应商",
        "Actions" => "操作",
        _ => source,
    }
}

/// 返回日文静态文案。
fn japanese_text(source: &'static str) -> &'static str {
    match source {
        "[View in the GUI]" => "[GUIで表示]",
        "interrupted" => "中断",
        "done" => "完了",
        "failed" => "失敗",
        "ended" => "終了",
        "running" => "実行中",
        "Busy" => "作業中",
        "Idle" => "待機",
        "Error" => "エラー",
        "Unknown" => "不明",
        "Waiting for content…" => "内容を待っています…",
        "Close panel" => "パネルを閉じる",
        "Hide panel (F3)" => "パネルを隠す（F3）",
        "Dock right (F4 cycles layout)" => "右に固定（F4 で切り替え）",
        "Dock at bottom (F4 cycles layout)" => "下に固定（F4 で切り替え）",
        "Open as modal (F4 cycles layout)" => "モーダルで表示（F4 で切り替え）",
        "Show live panel (F3)" => "パネルを表示（F3）",
        "Preparing chart…" => "グラフを準備中…",
        "Loading image…" => "画像を読み込み中…",
        "Switch between Agents and N:M:K" => "Agents と N:M:K を切り替え",
        "Back from the open terminal or document" => "開いた端末や文書から戻る",
        "Develop" => "開発",
        "Verify" => "検証",
        "Land" => "マージ",
        "For you" => "回答待ち",
        "Wait" => "待機",
        "failed: case \"{detail}\"" => "失敗：ケース「{detail}」",
        "failed: {detail}" => "失敗：{detail}",
        "sent back: {detail}" => "差し戻し：{detail}",
        "conflicts with the target branch" => "対象ブランチと競合",
        "start {detail} (stopped)" => "{detail} を起動（停止中）",
        "start {detail} (its process ended: {status})" => {
            "{detail} を起動（プロセス終了：{status}）"
        }
        "{detail} has no git identity" => "{detail} に git の身元がない",
        "look at {detail}'s terminal: it never connected" => "{detail} の端末を確認：未接続",
        "settle the test machines and how tests run" => "テスト機とテストの実行方法を決める",
        "confirm the resume (paused: {detail})" => "再開を確認（一時停止：{detail}）",
        "no K on it yet" => "割り当て待ち",
        "no K on it yet, {detail} is idle" => "割り当て待ち、{detail} は空き",
        "{detail} is idle" => "{detail} は空き",
        "no M owns it" => "M なし",
        "For you: {detail}" => "回答待ち：{detail}",
        "Stuck: {detail}" => "停滞：{detail}",
        "Waits for {detail}" => "{detail} を待つ",
        "Nothing to do yet" => "まだ作業はありません",
        "{count} finished earlier" => "以前に完了 {count} 件",
        "now" => "現在",
        "Conversation" => "会話",
        "Back to now" => "現在に戻る",
        "Zoom in" => "拡大",
        "Zoom out" => "縮小",
        "↑↓ Row   Enter Open   ←→ Time   +- Zoom   0 Now   [ ] NS   Tab List" => {
            "↑↓ 行   Enter 開く   ←→ 時間   +- 拡大縮小   0 現在   [ ] NS   Tab 一覧"
        }
        "Answer" => "回答",
        "NMK requires Git 2.40 or newer. Install Git and retry." => {
            "NMK には Git 2.40 以降が必要です。Git をインストールして再試行してください。"
        }
        "NMK requires Git 2.40 or newer. Found {found}." => {
            "NMK には Git 2.40 以降が必要です。現在は {found} です。"
        }
        "Git did not answer within 10 s. Check the Git installation and retry." => {
            "Git が 10 秒以内に応答しませんでした。Git のインストールを確認して再試行してください。"
        }
        "gsdv commits accepted changes as you: set user.name and user.email in git (git config --global user.name …), then confirm recovery in M." => {
            "gsdv は検収済みの変更をあなたとしてコミットします。git で user.name と user.email を設定し（git config --global user.name …）、M で復旧を確認してください。"
        }
        "Store unreadable (file kept, nothing will be saved): {reason}" => {
            "store を読み込めません（ファイルはそのまま、今回は何も保存しません）：{reason}"
        }
        "NMK ledger unreadable (file kept, NMK stays off): {reason}" => {
            "NMK 台帳を読み込めません（ファイルはそのまま、NMK は動きません）：{reason}"
        }
        "Awaiting reply" => "返信待ち",
        "The document changed since editing began" => "編集開始後に文書が変更されました",
        "Mark as merged" => "マージ済みにする",
        "Overview" => "概要",
        "New NS" => "NS を作成",
        "Rename NS…" => "NS の名前を変更…",
        "Rename…" => "名前を変更…",
        "Remove NS" => "NS を外す",
        "Remove NS {name}? Its documents, branches and conversations stay; a new NS of the same name brings all of it back." => {
            "NS「{name}」を外しますか？ドキュメント・ブランチ・会話は残り、同じ名前の NS を作ると元に戻ります。"
        }
        "Remove NS {name}? This stops {agents}. Its documents, branches and conversations stay; a new NS of the same name brings all of it back." => {
            "NS「{name}」を外しますか？{agents} が止まります。ドキュメント・ブランチ・会話は残り、同じ名前の NS を作ると元に戻ります。"
        }
        "NS ID (a-z, 0-9, -)" => "NS ID（a-z、0-9、-）",
        "Pending" => "確認待ち",
        "Finished" => "完了",
        "Running N" => "稼働中",
        "Open its terminal" => "端末を開く",
        "Open the terminal of its N" => "N の端末を開く",
        "Talk about it with an N of its own" => "専用の N で話す",
        "Nothing changed yet" => "変更はまだありません",
        "{asked} to confirm · {open} under way" => "確認待ち {asked} · 進行中の変更 {open}",
        "Pending ({count})" => "確認待ち（{count}）",
        "Documents" => "ドキュメント",
        "Machines" => "マシン",
        "Free" => "空き",
        "Partly in use" => "一部使用中",
        "Whole machine in use" => "全体を使用中",
        "Out of use" => "停止中",
        "Reading the machines..." => "マシンを読み込み中…",
        "This workspace tests on this computer only" => {
            "このワークスペースはこのコンピューターだけでテストします"
        }
        "How tests use machines is not settled yet" => {
            "テスト用マシンの使い方はまだ決まっていません"
        }
        "No machines registered" => "登録されたマシンはありません",
        "Queue ({count})" => "待ち行列 ({count})",
        "Queue ({count}), stopped" => "待ち行列 ({count})、停止中",
        "Exclusive: {names}" => "占有：{names}",
        "Shared: {names}" => "共有：{names}",
        "the whole machine" => "マシン全体",
        ", " => "、",
        "Confirm resume" => "再開を確認",
        "NMK paused by {detail}" => "NMK 一時停止中（{detail}）",
        "Stalled" => "停滞",
        "Suspected spin" => "空回りの疑い",
        "Unclaimed work" => "未着手の変更あり",
        "Unread {count}" => "未読 {count}",
        "No N yet" => "N はまだありません",
        "Inactive only ({count})" => "未開始のみ（{count}）",
        "Running N only ({count})" => "稼働中のみ（{count}）",
        "Show finished ({count})" => "完了も表示（{count}）",
        "Show finished and removed ({count})" => "完了と外した行も表示（{count}）",
        "Show finished and unclaimed ({count})" => "完了と担当なしも表示（{count}）",
        "Show finished, removed and unclaimed ({count})" => {
            "完了・外した行・担当なしも表示（{count}）"
        }
        "Removed" => "外した行",
        "Unclaimed" => "担当なし",
        "Remove from the N list" => "N の一覧から外す",
        "Put back in the list" => "一覧に戻す",
        "No M" => "M なし",
        "No M yet" => "M はまだありません",
        "Nothing pending" => "確認待ちはありません",
        "Click an NS to open its main dialogue" => "NS をクリックしてメイン対話を開く",
        "The main dialogue isn't running: Enter starts it" => {
            "メイン対話は動いていません。Enter で起動します"
        }
        "It isn't running: Enter starts it" => "動いていません。Enter で起動します",
        "Right click for overview, role settings, new NS and pause" => {
            "右クリックでメニュー：概要、ロール設定、NS を作成、一時停止"
        }
        "Document" => "ドキュメント",
        "Details" => "説明",
        "Closed" => "クローズ済み",
        "Running" => "実行中",
        "Not running" => "停止中",
        "Stopped" => "停止済み",
        "Restart" => "再起動",
        "Start" => "起動",
        "Stop" => "停止",
        "Main dialogue" => "メイン対話",
        "Main dialogue / N" => "メイン対話 / N",
        "waited {age}" => "{age} 待ち",
        "{age} ago" => "{age}前",
        "<1 min" => "1 分未満",
        "{n} min" => "{n} 分",
        "{n} h" => "{n} 時間",
        "{n} d" => "{n} 日",
        " and {count} in all" => " ほか計 {count} 件",
        "{count} items" => "{count} 件",
        "Confirm recovery" => "復旧を確認",
        "Workspace paused" => "作業領域を一時停止中",
        "Decision" => "確認待ち",
        "Review" => "検収待ち",
        "Open Agent" => "Agent を開く",
        "Needs confirmation" => "要確認",
        "Open Agent terminal" => "Agent ターミナルを開く",
        "Edit" => "編集",
        "Full screen · Esc closes" => "全画面 · Esc で閉じる",
        "Editor" => "編集",
        "Preview" => "プレビュー",
        "Coordination" => "連携",
        "Blocked parts" => "ブロック",
        "Handoff" => "引き継ぎ",
        "Not ready" => "未準備",
        "Repository" => "リポジトリ",
        "repository" => "リポジトリ",
        "In flight" => "進行中",
        "No spec" => "spec なし",
        "Unresolved references" => "未解決の参照",
        "Name collision" => "リポジトリ名の重複",
        "Coordination nodes" => "連携ノード",
        "Default branch" => "既定ブランチ",
        "No default branch" => "既定ブランチ未定",
        "No default branch: {repos}. Set it in gsdv: ask an N to run `gsdv nmk branch <repo> <branch>`." => {
            "既定ブランチ未定：{repos}。gsdv で設定してください：N に `gsdv nmk branch <リポジトリ> <ブランチ>` を実行させます。"
        }
        "Add Agent" => "Agent を追加",
        "Add a project directory to start an agent session or browse Markdown." => {
            "プロジェクトディレクトリを追加すると、Agent セッションの開始や Markdown の閲覧ができます。"
        }
        "Add agent tab..." => "Agent タブを追加…",
        "Add column + agent..." => "列と Agent を追加…",
        "Add row + agent..." => "行と Agent を追加…",
        "Add project..." => "プロジェクトを追加…",
        "Add task..." => "タスクを追加…",
        "Add step..." => "ステップを追加…",
        "Additional no_proxy" => "追加の no_proxy アドレス",
        "Agent / Provider" => "Agent / プロバイダ",
        "Agent type" => "Agent の種類",
        "Agent..." => "Agent…",
        "Agents" => "Agent 一覧",
        "Apply" => "適用",
        "Browse" => "参照",
        "Change directory..." => "ディレクトリを変更…",
        "Changes to project overrides restart this project’s NMK sessions." => {
            "プロジェクト設定を変更すると、このプロジェクトの NMK セッションが再起動します。"
        }
        "Close and delete this subagent?" => "このサブ Agent を閉じて削除しますか？",
        "Close column" => "列を閉じる",
        "Close this column and all subagents inside it?" => {
            "この列と列内のすべてのサブ Agent を閉じますか？"
        }
        "Close this row and all subagents inside it?" => {
            "この行と行内のすべてのサブ Agent を閉じますか？"
        }
        "Close workspace '{name}'?" => "ワークスペース「{name}」を閉じますか？",
        "Codex CLI default" => "Codex CLI の既定値",
        "Codex provider" => "Codex プロバイダ",
        "Collapse column" => "列を折りたたむ",
        "Collapse other columns" => "ほかの列を折りたたむ",
        "Default" => "既定",
        "Delete folder" => "フォルダを削除",
        "Delete this workflow step and its children?" => "このステップと子ステップを削除しますか？",
        "Delete workflow project '{name}' and all tasks?" => {
            "プロジェクト「{name}」とすべてのタスクを削除しますか？"
        }
        "Delete workflow task '{name}'?" => "タスク「{name}」を削除しますか？",
        "Destroy Agent" => "Agent を削除",
        "Destroy this Workflow Agent association?" => {
            "このワークフローの Agent の関連付けを削除しますか？"
        }
        "Discard pending item" => "送信待ちの項目を破棄",
        "Equalize cols" => "列幅を均等に",
        "Equalize columns" => "列幅を均等に",
        "Equalize rows" => "行の高さを均等に",
        "Expand all Agent panes" => "すべての Agent ペインを展開",
        "Font size" => "フォントサイズ",
        "Global defaults · D inherits · next agent launch" => {
            "グローバル既定値 · D は継承 · 次回の Agent 起動時に適用"
        }
        "Layout" => "レイアウト",
        "Mirror protocol" => "プロキシプロトコルを統一",
        "Model" => "モデル",
        "Model provider" => "モデルプロバイダ",
        "Move agent" => "Agent を移動",
        "Move tab left" => "タブを左へ",
        "Move tab right" => "タブを右へ",
        "Move tab to head" => "タブを先頭へ",
        "Move tab to tail" => "タブを末尾へ",
        "Move to left column" => "左の列へ移動",
        "Move to right column" => "右の列へ移動",
        "NMK Settings" => "NMK 設定",
        "NMK Settings…" => "NMK 設定…",
        "Network Proxy" => "ネットワークプロキシ",
        "New session" => "新しいセッション",
        "No recent Helix targets" => "最近の Helix ターゲットはありません",
        "Off" => "オフ",
        "On" => "オン",
        "Open" => "開く",
        "Question" => "質問",
        "(recommended: {choice})" => "（推奨：{choice}）",
        "(recommended)" => "（推奨）",
        "Options" => "選択肢",
        "[detail]" => "[詳細]",
        "Document changes" => "ドキュメント変更",
        "{added} chars" => "{added} 字",
        "you typed {said} chars → {change}, steps added {steps}" => {
            "入力 {said} 字 → {change}、追加 step {steps}"
        }
        "No document changes" => "ドキュメント変更はまだありません",
        "Docs" => "変更",
        "Reading the change…" => "変更を読み込み中…",
        "No text changed in this commit" => "このコミットにテキストの変更はありません",
        "Replies" => "返信",
        "No questions for you" => "回答待ちの質問はありません",
        "Waiting for a K" => "割り当て待ち",
        "Developing" => "開発中",
        "in talk " => "相談中 ",
        "Inactive" => "未開始",
        "No acceptance case" => "受入ケースなし",
        "No joint acceptance case" => "合同検証のケースなし",
        "Joint acceptance" => "合同検証",
        "Joint, after {steps}" => "合同検証、{steps} 待ち",
        "Active" => "開始済み",
        "Begin" => "始める",
        "Not now" => "今はしない",
        "Verifying" => "検証中",
        "Being accepted" => "検収中",
        "Landing" => "マージ中",
        "Waiting to land" => "マージ待ち",
        "[Change]" => "[変更]",
        "Change" => "変更",
        "Tell {node}: " => "{node} へ：",
        "Save changes before quitting?" => "終了する前に変更を保存しますか？",
        "Waiting for {detail}" => "{detail} 待ち",
        "Moving" => "進行中",
        "Stuck" => "停滞",
        "Unattended" => "担当なし",
        "working" => "作業中",
        "working on {detail}" => "{detail} を作業中",
        "idle" => "待機中",
        "waiting on it" => "これを待機",
        "waiting for {detail}" => "{detail} を待機",
        "held" => "保留",
        "waiting for a worktree" => "worktree 待ち",
        "not running" => "未起動",
        "nobody on it" => "担当者なし",
        ", {count} more" => "、他 {count} 件",
        "none" => "なし",
        "K: {detail}" => "K: {detail}",
        "N: {detail}" => "N: {detail}",
        "Waits for: {detail}" => "待機先: {detail}",
        "Blocks: {detail}" => "ブロック: {detail}",
        "Waiting for an intent" => "意図待ち",
        "Held: {detail}" => "保留：{detail}",
        "Failed: {detail}" => "失敗：{detail}",
        "Landed" => "マージ済み",
        "Cancelled" => "取り消し済み",
        "blocks {count}" => "{count} 件をブロック",
        "{label} stopped by the breaker" => "{label} はリピートブレーカーで停止しました",
        "{label} is not running" => "{label} は実行されていません",
        "{label}: nobody is working on its change" => "{label} の変更は誰も作業していません",
        "{label} provider keeps failing" => "{label} のプロバイダーが失敗し続けています",
        "Work stalled: nothing has moved for {age}" => "作業停滞：{age} 何も進んでいません",
        "{count} message" | "{count} messages" => "{count} 通",
        "{count} change" | "{count} changes" => "{count} 件の変更",
        "blocks {what}" => "{what} をブロック",
        "[Restart]" => "[再起動]",
        "Pomodoro Settings" => "ポモドーロ設定",
        "Proxy URL" => "プロキシ URL",
        "Remove registration" => "登録を解除",
        "Rename agent..." => "Agent の名前を変更…",
        "Rename subagent..." => "サブ Agent の名前を変更…",
        "Restart this Agent and resume its session?" => {
            "この Agent を再起動してセッションを再開しますか？"
        }
        "Restart this Agent with a new session?" => {
            "この Agent を新しいセッションで再起動しますか？"
        }
        "Resume session" => "セッションを再開",
        "Scan sub-workflows" => "サブワークフローを検索",
        "Session ID" => "セッション ID",
        "Set Code work-dir..." => "コードの作業ディレクトリを設定…",
        "Set model provider..." => "モデルプロバイダを設定…",
        "Set model..." => "モデルを設定…",
        "Set work-dir..." => "作業ディレクトリを設定…",
        "Switch agent and resume its previous session if available?" => {
            "Agent を切り替えて、以前のセッションがあれば再開しますか？"
        }
        "Switching Agent type starts a new session." => {
            "Agent の種類を切り替えると新しいセッションが始まります。"
        }
        "TITLE" => "タイトル",
        "Value" => "値",
        "Warning %" => "通知しきい値（%）",
        "Work-dir" => "作業ディレクトリ",
        "Tab: Next    Space: Choose    Click a heading to set all" => {
            "Tab 次へ    Space 選択    見出しで一括設定"
        }
        "Set {column} for all applicable roles" => "適用できる全ロールの{column}を設定",
        "subagent name" => "サブ Agent 名",
        "Provider" => "プロバイダ",
        "Exit Markdown" => "Markdown を閉じる",
        "Repo" => "リポジトリ",
        "Quick actions" => "クイック操作",
        "Collapse sidebar" => "サイドバーを折りたたむ",
        "Expand sidebar" => "サイドバーを展開",
        "Focus" => "集中",
        "Project" => "プロジェクト",
        "Task" => "タスク",
        "Step" => "ステップ",
        "[Exit]" => "[終了]",
        "[x] Rank" => "[x] 順位",
        "[ ] Rank" => "[ ] 順位",
        "Dir" => "目次",
        "POMODORO" => "ポモドーロ",
        "STATUS" => "状態",
        "DISABLED" => "無効",
        "REMAIN" => "残り",
        "Warn at remaining" => "残量通知",
        "[Disable]" => "[無効]",
        "[Enable] " => "[有効]",
        "[Work W]" => "[作業 W]",
        "[Rest R]" => "[休憩 R]",
        "[Settings S]" => "[設定 S]",
        "Esc close" => "Esc で閉じる",
        "REST COMPLETE" => "休憩終了",
        "Esc · return to work" => "Esc · 作業に戻る",
        "[Pomodoro off]" => "[ポモドーロ無効]",
        "WORK" => "作業",
        "QUIET" => "待機",
        "REST" => "休憩",
        "READY" => "準備完了",
        "RETURN" => "作業再開",
        "Version {version}" => "バージョン {version}",
        "egui desktop" => "egui デスクトップ",
        "Single-process egui workspace for Markdown projects, embedded agents, and terminal surfaces." => {
            "Markdown プロジェクト、組み込み Agent、ターミナルに対応した単一プロセスの egui ワークスペース。"
        }
        "Rail, outline tree, Markdown editor, rendered preview, embedded Agent, and workspace terminal." => {
            "ワークスペース一覧、アウトライン、Markdown 編集・プレビュー、組み込み Agent、ターミナル。"
        }
        "Runtime" => "実行環境",
        "Single-process eframe app with direct alacritty_terminal embedded child processes." => {
            "単一プロセスの eframe アプリ。alacritty_terminal で子プロセスを組み込みます。"
        }
        "Graphics" => "グラフィックス",
        "adapter not selected yet" => "アダプター未選択",
        "Storage" => "ストレージ",
        "Workspace metadata and UI state are persisted under ~/.gsdv/store." => {
            "ワークスペース情報と画面状態を ~/.gsdv/store に保存します。"
        }
        "Design" => "デザイン",
        "Open-source licenses" => "オープンソースライセンス",
        "Formulas and TikZ pictures use these bundled TeX files and fonts." => {
            "数式と TikZ 図は、同梱の TeX ファイルとフォントを使います。"
        }
        "Light desktop workspace, dense navigation, shallow borders, and keyboard-first routing." => {
            "明るいデスクトップ、コンパクトなナビゲーション、細い境界線、キーボード中心の操作。"
        }
        "Image Gallery" => "画像ギャラリー",
        "Project key" => "プロジェクトキー",
        "Task key" => "タスクキー",
        "Step title" => "ステップ名",
        "Description" => "説明",
        "Change Workspace Directory" => "ワークスペースのディレクトリを変更",
        "Starting Agent..." => "Agent を起動中…",
        "Path" => "パス",
        "[Confirm]" => "[確認]",
        "[Cancel]" => "[取消]",
        "[Submit]" => "[送信]",
        "[Submit to all NS]" => "[全 NS に送信]",
        "Tab: Next  ↑↓: Choose" => "Tab 次へ  ↑↓ 選択",
        "Tab: Next" => "Tab 次へ",
        "↑↓: Choose" => "↑↓ 選択",
        "Enter: Submit  Esc: Cancel" => "Enter 送信  Esc キャンセル",
        "Other..." => "その他…",
        "Unsaved Markdown" => "未保存の Markdown",
        "Save changes before switching?" => "切り替える前に変更を保存しますか？",
        "[Save]" => "[保存]",
        "[Discard]" => "[破棄]",
        "No file" => "ファイルなし",
        "no workspace" => "ワークスペースなし",
        "[md]-Unsaved" => "[md]-未保存",
        "[md]-Saved" => "[md]-保存済み",
        "[memo]-Error" => "[memo]-エラー",
        "[memo]-Saved" => "[memo]-保存済み",
        "WORKSPACES" => "ワークスペース",
        "New Workspace" => "新規ワークスペース",
        "New workspace" => "新規ワークスペース",
        "Open workspace" => "ワークスペースを開く",
        "Home Root" => "ホーム",
        "Workspace Root" => "現在のワークスペース",
        "File system" => "ファイルシステム",
        "Root" => "ルート",
        "Folder" => "フォルダ",
        "Loading..." => "読み込み中…",
        "No Markdown here" => "Markdown はありません",
        "Close workspace" => "ワークスペースを閉じる",
        "Change workspace directory" => "ワークスペースのディレクトリを変更",
        "Outline" => "アウトライン",
        "Work-flow" => "ワークフロー",
        "No favorites" => "お気に入りなし",
        "Loading workflow..." => "ワークフローを読み込み中...",
        "No workflow projects" => "ワークフロープロジェクトなし",
        "Workflow path copied" => "ワークフローのパスをコピーしました",
        "Workflow" => "ワークフロー",
        "Copy path" => "パスをコピー",
        "Open project" => "プロジェクトを開く",
        "Open root.md" => "root.md を開く",
        "Rename project" => "プロジェクト名を変更",
        "Add project" => "プロジェクトを追加",
        "Add task" => "task を追加",
        "Delete project" => "プロジェクトを削除",
        "Rename task" => "task 名を変更",
        "Add step" => "step を追加",
        "Delete task" => "task を削除",
        "Rename step" => "step 名を変更",
        "Merge steps" => "step を結合",
        "Delete step" => "step を削除",
        "Select a workflow task." => "ワークフロー task を選択してください。",
        "Select a workflow step to edit." => "編集するワークフロー step を選択してください。",
        "No active workspace." => "アクティブなワークスペースがありません。",
        "No steps" => "step なし",
        "Notifications" => "通知",
        "{count} lines" => "{count} 行",
        "Clear" => "クリア",
        "No notifications" => "通知なし",
        "Memo" => "メモ",
        "Open a workspace" => "ワークスペースを開く",
        "Add" => "追加",
        "Recent Markdown" => "最近の Markdown",
        "Unsaved Changes" => "未保存の変更",
        "Unsaved Workflow" => "未保存のワークフロー",
        "New Workflow Project" => "ワークフロープロジェクトを作成",
        "New Workflow Task" => "ワークフロー Task を作成",
        "New Workflow Step" => "ワークフロー Step を作成",
        "Rename Workflow" => "ワークフロー名を変更",
        "Merge Workflow Steps" => "ワークフロー Step を結合",
        "Confirm Workflow Delete" => "ワークフロー削除の確認",
        "Create Markdown" => "Markdown を作成",
        "Create Folder" => "フォルダを作成",
        "Rename" => "名前を変更",
        "Confirm Delete" => "削除の確認",
        "Close Workspace" => "ワークスペースを閉じる",
        "Focus workspace" => "ワークスペースをフォーカス",
        "Unfocus workspace" => "ワークスペースのフォーカスを解除",
        "Show focused workspaces only" => "フォーカスしたワークスペースのみ表示",
        "Spotlight mode" => "集中モード",
        "Spotlight rank mode" => "優先モード",
        "Exit spotlight mode" => "集中モードを終了",
        "No spotlight agents" => "集中 Agent はありません",
        "Change Workspace Directory Failed" => "ワークスペースのディレクトリ変更に失敗しました",
        "Add Subagent" => "サブ Agent を追加",
        "Close Subagent" => "サブ Agent を閉じる",
        "Close Agent Column" => "Agent 列を閉じる",
        "Close Agent Row" => "Agent 行を閉じる",
        "Restart Agent" => "Agent を再起動",
        "Switch Agent" => "Agent を切り替え",
        "Switch Theme" => "テーマを切り替え",
        "Agent Exited" => "Agent が終了しました",
        "Help" => "ヘルプ",
        "Settings" => "設定",
        "About gsdv" => "gsdv について",
        "You have unsaved changes" => "未保存の変更があります",
        "Save before switching files, discard edits, or stay on the current file." => {
            "ファイルを切り替える前に保存、破棄、または現在のファイルに留まってください。"
        }
        "You have unsaved workflow changes" => "未保存のワークフロー変更があります",
        "Save both panes before switching, discard edits, or stay here." => {
            "切り替える前に両方のペインを保存、破棄、またはここに留まってください。"
        }
        "Discard" => "破棄",
        "Save" => "保存",
        "Save to all NS" => "全 NS に保存",
        "New workflow task" => "ワークフロー task を作成",
        "New workflow step" => "ワークフロー step を作成",
        "Merge workflow steps" => "ワークフロー step を結合",
        "Merge" => "結合",
        "Rename workflow project" => "ワークフロープロジェクト名を変更",
        "Rename workflow task" => "ワークフロー task 名を変更",
        "Rename workflow step" => "ワークフロー step 名を変更",
        "Delete workflow item?" => "ワークフロー項目を削除しますか？",
        "Create New Markdown File" => "Markdown ファイルを作成",
        "Create New Folder" => "フォルダを作成",
        "Enter a single file or folder name." => {
            "ファイル名またはフォルダ名を 1 つだけ入力してください。"
        }
        "Delete markdown file?" => "Markdown ファイルを削除しますか？",
        "Delete folder?" => "フォルダを削除しますか？",
        "Deleted item" => "項目を削除しました",
        "Delete Failed" => "削除に失敗しました",
        "Cannot delete an outline root." => "outline のルートは削除できません。",
        "Close workspace?" => "ワークスペースを閉じますか？",
        "This removes the workspace from gsdv and deletes its workspace memo file under ~/.gsdv/workspaces/<workspace-hash>/memo.md. The project directory itself is not deleted." => {
            "gsdv からこのワークスペースを削除し、~/.gsdv/workspaces/<workspace-hash>/memo.md のメモファイルも削除します。プロジェクトディレクトリ自体は削除されません。"
        }
        "Name" => "名前",
        "Common" => "よく使う",
        "Location" => "場所",
        "New name" => "新しい名前",
        "Current path" => "現在のパス",
        "PROJECT" => "PROJECT",
        "TASK" => "TASK",
        "KEY" => "KEY",
        "DESC" => "DESC",
        "CURRENT" => "CURRENT",
        "Create" => "作成",
        "Delete" => "削除",
        "New subagent" => "サブ Agent を作成",
        "NAME" => "名前",
        "AGENT TYPE" => "AGENT 種別",
        "SESSION ID (OPTIONAL)" => "SESSION ID（任意）",
        "resume an existing session" => "既存の session を再開",
        "Restart agent?" => "Agent を再起動しますか？",
        "Resume keeps the stored session id. New clears the stored session and starts fresh." => {
            "Resume は保存済み session id を保持します。New は session を消去して新規開始します。"
        }
        "Restart New" => "新規で再起動",
        "Restart Resume" => "再開して再起動",
        "Switch agent?" => "Agent を切り替えますか？",
        "Switching agent type clears this workspace's stored session id and starts a new session." => {
            "Agent 種別を切り替えると、このワークスペースの保存済み session id を消去して新しい session を開始します。"
        }
        "Switch" => "切り替え",
        "Switch theme?" => "テーマを切り替えますか？",
        "The active agent will gracefully exit, then resume so it can reload terminal colors for {mode} mode." => {
            "アクティブな Agent は正常終了してから再開し、{mode} モードのターミナル色を再読み込みします。"
        }
        "Agent exited abnormally" => "Agent が異常終了しました",
        "The embedded agent process ended with {status}. You can try the same command outside gsdv to inspect the failure." => {
            "埋め込み Agent プロセスは {status} で終了しました。gsdv 外で同じコマンドを実行して失敗を確認できます。"
        }
        "Command" => "コマンド",
        "If you confirm, gsdv will start this workspace's agent again without resume. Cancel leaves the terminal as-is." => {
            "確認すると、gsdv は resume なしでこのワークスペースの Agent を再起動します。キャンセルするとターミナルはそのままです。"
        }
        "Start Without Resume" => "resume なしで開始",
        "Theme" => "テーマ",
        "Light" => "ライト",
        "Dark" => "ダーク",
        "Terminal backend" => "ターミナルバックエンド",
        "Workspace persistence" => "ワークスペース保存",
        "Agent status" => "Agent 状態",
        "Interface language" => "UI 言語",
        "New workspace agent" => "新規ワークスペース Agent",
        "General" => "一般",
        "Max FPS" => "最大 FPS",
        "Caps application-scheduled repaint requests." => {
            "アプリが要求する再描画頻度を制限します。"
        }
        "Agent" => "Agent",
        "Md" => "Markdown",
        "Add row" => "行を追加",
        "Add col" => "列を追加",
        "Close row" => "行を閉じる",
        "Close col" => "列を閉じる",
        "Close subagent" => "サブ Agent を閉じる",
        "Collapse col" => "列を折りたたむ",
        "Collapse other cols" => "他の列を折りたたむ",
        "Collapse row" => "行を折りたたむ",
        "Collapse other rows" => "他の行を折りたたむ",
        "Move to left col" => "左の列へ移動",
        "Move to right col" => "右の列へ移動",
        "Move to upper row" => "上の行へ移動",
        "Move to lower row" => "下の行へ移動",
        "Close Agent column?" => "Agent 列を閉じますか？",
        "Close subagent?" => "サブ Agent を閉じますか？",
        "Close Agent row?" => "Agent 行を閉じますか？",
        "Close Column" => "列を閉じる",
        "Close Row" => "行を閉じる",
        "This closes the column and deletes {count} agent(s) in it." => {
            "この列を閉じ、中の Agent {count} 件を削除します。"
        }
        "This closes the subagent and deletes its session state." => {
            "このサブ Agent を閉じ、セッション状態を削除します。"
        }
        "This closes the row and deletes {count} agent(s) in it." => {
            "この行を閉じ、中の Agent {count} 件を削除します。"
        }
        "No agent tab." => "Agent タブがありません。",
        "Auto go after idle minutes" => "アイドル後に自動 go する分数",
        "Sends go once when a Busy agent has no new output." => {
            "Busy の Agent に新しい出力がないとき、一度だけ go を送信します。"
        }
        "Quick replies" => "クイック返信",
        "New quick reply" => "新しいクイック返信",
        "Add quick reply" => "クイック返信を追加",
        "Quick reply" => "クイック返信",
        "Shown in the Agent right-click menu and under TUI agent terminals." => {
            "Agent の右クリックメニューと TUI の Agent ターミナル下部に表示されます。"
        }
        "Remote server" => "リモートサーバー",
        "Enable remote server" => "リモートサーバーを有効化",
        "Listens for the built-in remote HTTP and WebSocket API." => {
            "組み込みのリモート HTTP / WebSocket API を待ち受けます。"
        }
        "Listen address" => "待ち受けアドレス",
        "Port" => "ポート",
        "Plugins" => "プラグイン",
        "Plugins (pages, sites, pets, sound, video…)" => {
            "プラグイン（ページ、サイト、ペット、音声、動画…）"
        }
        "openai-docs (OpenAI documentation)" => "openai-docs（OpenAI ドキュメント）",
        "skill-creator (write skills)" => "skill-creator（スキル作成）",
        "skill-installer (install skills)" => "skill-installer（スキル導入）",
        "imagegen (generate images)" => "imagegen（画像生成）",
        "imagegen only" => "imagegen だけ残す",
        "Tell Codex what each skill is for" => "スキルの説明を Codex に渡す",
        "Skill texts" => "スキルの説明",
        "[Save, imagegen only]" => "[保存、imagegen だけ残す]",
        "Edits Codex's config.toml, for new chats." => {
            "Codex の config.toml を変更します。新しい会話から有効です。"
        }
        "Web page" => "Web ページ",
        "empty: no login" => "空ならログイン不要",
        "Web password" => "Web パスワード",
        "Changes restart the listener after Settings events are processed." => {
            "変更後、Settings イベント処理でリスナーを再起動します。"
        }
        "Remote server stopped" => "リモートサーバーを停止しました",
        "Remote server listening on {address}" => "リモートサーバーは {address} で待ち受け中",
        "Remote server failed: {error}" => "リモートサーバー失敗: {error}",
        "Pomodoro" => "ポモドーロ",
        "Enable pomodoro" => "ポモドーロを有効化",
        "Work minutes" => "作業時間（分）",
        "Rest minutes" => "休憩時間（分）",
        "Warning remaining percent" => "残り割合の警告",
        "Rest shows a pixel cat; state resets when gsdv restarts." => {
            "休憩中はピクセル猫を表示します。gsdv 再起動で状態はリセットされます。"
        }
        "Fonts" => "フォント",
        "Default fonts" => "既定フォント",
        "Terminal" => "ターミナル",
        "Markdown editor" => "Markdown エディタ",
        "Fallback font" => "代替フォント",
        "Network proxy" => "ネットワークプロキシ",
        "Enable proxy" => "プロキシを有効化",
        "Disable this switch to keep proxy values saved without injecting them." => {
            "このスイッチをオフにすると、プロキシ設定を保存したままプロセスへ注入しません。"
        }
        "HTTP / HTTPS / SOCKS proxy" => "HTTP / HTTPS / SOCKS プロキシ",
        "Proxy is disabled; proxy and no_proxy values are saved but not injected." => {
            "プロキシは無効です。proxy と no_proxy は保存されますが注入されません。"
        }
        "Generate paired HTTP/SOCKS env vars" => "対応する HTTP/SOCKS 環境変数を生成",
        "When enabled, http:// also sets all_proxy=socks5://..., and socks5:// also sets http_proxy/https_proxy=http://...." => {
            "有効時は http:// が all_proxy=socks5://... も設定し、socks5:// が http_proxy/https_proxy=http://... も設定します。"
        }
        "Additional no_proxy entries" => "追加の no_proxy エントリ",
        "Built in, always included" => "内蔵、常に含む",
        "Effective no_proxy" => "有効な no_proxy",
        "Proxy changes are saved. Close Settings to restart open terminals, agents, and Helix sessions immediately." => {
            "プロキシ変更は保存済みです。設定を閉じると、開いているターミナル、Agent、Helix セッションをすぐ再起動します。"
        }
        "Proxy changes apply when terminal-backed sessions start." => {
            "プロキシ変更はターミナル系セッションの起動時に反映されます。"
        }
        "Waiting" => "待機中",
        "About" => "概要",
        "{shortcut} opens this panel. Esc closes it." => {
            "{shortcut} でこのパネルを開き、Esc で閉じます。"
        }
        "Current" => "現在",
        "or" => "または",
        "Global" => "グローバル",
        "Whole app" => "アプリ全体",
        "Show keyboard help" => "キーボードヘルプを表示",
        "Available from every workspace surface" => "すべてのワークスペース画面で利用可能",
        "Add workspace" => "ワークスペースを追加",
        "When text fields are not focused" => "テキスト欄にフォーカスがない時",
        "Open settings" => "設定を開く",
        "Capture an egui screenshot" => "egui スクリーンショットを撮る",
        "Toggle notifications" => "通知を切り替え",
        "Global output drawer" => "グローバル出力ドロワー",
        "Remove all notification lines" => "すべての通知行を削除",
        "Notification drawer" => "通知ドロワー",
        "Workspace" => "ワークスペース",
        "Rail, outline, and center tabs" => "レール、アウトライン、中央タブ",
        "Switch Busy workspace" => "Busy ワークスペースへ切り替え",
        "Workspace rail" => "ワークスペースレール",
        "Switch non-Busy workspace" => "非 Busy ワークスペースへ切り替え",
        "Select main agent" => "メイン Agent を選択",
        "Select first subagent" => "1 番目のサブ Agent を選択",
        "Select second subagent" => "2 番目のサブ Agent を選択",
        "Workspace center" => "ワークスペース中央",
        "Paste recent Markdown diffs to Agent" => "最近の Markdown diff を Agent に貼り付け",
        "Toggle recent Helix targets" => "最近の Helix ターゲットを切り替え",
        "Workspace and terminal drawer" => "ワークスペースとターミナルドロワー",
        "Toggle outline and Work-flow" => "アウトラインと Work-flow を切り替え",
        "Toggle extra tools" => "追加ツールを切り替え",
        "Agent center" => "Agent 中央",
        "Toggle Agent and Markdown" => "Agent と Markdown を切り替え",
        "Open files, folders, tabs, and rail entries" => {
            "ファイル、フォルダ、タブ、レール項目を開く"
        }
        "Left rail and outline panel" => "左レールとアウトラインパネル",
        "Open file and folder actions" => "ファイルとフォルダの操作を開く",
        "Outline panel" => "アウトラインパネル",
        "Markdown" => "Markdown",
        "Editor and preview" => "エディタとプレビュー",
        "Save active Markdown document" => "現在の Markdown 文書を保存",
        "Toggle editor and preview" => "エディタとプレビューを切り替え",
        "Markdown surface" => "Markdown 画面",
        "Switch between preview and editor" => "プレビューとエディタを切り替え",
        "Scroll the rendered preview" => "レンダリングプレビューをスクロール",
        "Preview panel" => "プレビューパネル",
        "Return to the last Markdown mode" => "直前の Markdown モードへ戻る",
        "Open recent Markdown outline" => "最近の Markdown アウトラインを開く",
        "Center tabs" => "中央タブ",
        "Embedded terminal surfaces" => "埋め込みターミナル画面",
        "Toggle workspace terminal drawer" => "ワークスペースターミナルドロワーを切り替え",
        "Workspace route" => "ワークスペースルート",
        "Send current Helix file line to Agent" => "現在の Helix ファイル行を Agent に送る",
        "Helix drawer" => "Helix ドロワー",
        "Open terminal file line in Helix" => "ターミナルのファイル行を Helix で開く",
        "Agent terminal output" => "Agent ターミナル出力",
        "Send input to the active terminal process" => "アクティブなターミナルプロセスへ入力を送る",
        "Agent, workspace terminal, Helix drawer" => {
            "Agent、ワークスペースターミナル、Helix ドロワー"
        }
        "Check that the configured shell or Codex command is available." => {
            "設定された shell または Codex コマンドが利用可能か確認してください。"
        }
        "Check that the configured shell is available." => {
            "設定された shell が利用可能か確認してください。"
        }
        "Check that the Helix executable `hx` is available." => {
            "Helix 実行ファイル `hx` が利用可能か確認してください。"
        }
        "Starting Agent terminal..." => "Agent ターミナルを起動中...",
        "Starting workspace terminal..." => "ワークスペースターミナルを起動中...",
        "Starting Helix..." => "Helix を起動中...",
        "Agent terminal failed to start" => "Agent ターミナルの起動に失敗しました",
        "Workspace terminal failed to start" => "ワークスペースターミナルの起動に失敗しました",
        "Helix failed to start" => "Helix の起動に失敗しました",
        "No backend error was reported." => "バックエンドエラーは報告されていません。",
        "Retry" => "再試行",
        "Open keyboard help" => "キーボードヘルプを開く",
        "Rest" => "休憩",
        "Start rest now" => "今すぐ休憩を開始",
        "Pomodoro is disabled in settings" => "ポモドーロは設定で無効です",
        "Work" => "作業",
        "Reset" => "リセット",
        "Start work now" => "今すぐ作業を開始",
        "Reset work timer" => "作業タイマーをリセット",
        "Work ended, resting for {minutes} minutes" => "作業終了、{minutes} 分休憩します",
        "Quiet now, continue resting" => "静かになりました。休憩を続けます",
        "Rest ended, press any key to start work" => "休憩終了。任意の入力で作業を開始します",
        "Working for {minutes} minutes" => "{minutes} 分の作業を開始",
        "Input detected, waiting for quiet to continue rest" => {
            "入力を検出。静かになるまで待って休憩を続けます"
        }
        "Input detected, returning to work" => "入力を検出。作業に戻ります",
        "Resting {time}" => "休憩中 {time}",
        "No document selected" => "ドキュメント未選択",
        "Select a markdown file to preview rendered content." => {
            "レンダリング内容をプレビューする Markdown ファイルを選択してください。"
        }
        "Select a markdown file to start editing." => {
            "編集する Markdown ファイルを選択してください。"
        }
        "No headings" => "見出しなし",
        "No recently viewed Markdown" => "最近表示した Markdown はありません",
        "New markdown" => "Markdown を作成",
        "New folder" => "フォルダを作成",
        "Attach directory" => "ディレクトリを追加",
        "Remove attached directory" => "追加ディレクトリを解除",
        "Directory not found" => "ディレクトリが見つかりません",
        "Directory already attached" => "ディレクトリは追加済みです",
        "Reveal in Finder" => "Finder で表示",
        "Copy absolute path" => "絶対パスをコピー",
        "Copy relative path" => "相対パスをコピー",
        "Refresh" => "更新",
        "NMK overview" => "NMK 全体ビュー",
        "Unfavorite" => "お気に入り解除",
        "Favorite" => "お気に入り",
        "Open in Editor" => "エディタで開く",
        "Open in Preview" => "プレビューで開く",
        "Delete markdown" => "Markdown を削除",
        "Show outline" => "アウトラインを表示",
        "Hide outline" => "アウトラインを非表示",
        "Copy session ID" => "session ID をコピー",
        "Copy session ID (after chat)" => "session ID をコピー（チャット後）",
        "Start agent" => "Agent を起動",
        "Start scheduling" => "スケジューリングを開始",
        "Schedule all unfinished steps" => "未完了のステップをすべてスケジュール",
        "Already active" => "進行中",
        "Queued" => "キューに追加",
        "Stop agent" => "Agent を停止",
        "Spotlight registration" => "集中登録",
        "Spotlight level 1" => "レベル 1",
        "Spotlight level 2" => "レベル 2",
        "Spotlight level 3" => "レベル 3",
        "Remove spotlight registration" => "登録を解除",
        "Collapse spotlight sidebar" => "フォーカスサイドバーを折りたたむ",
        "Expand spotlight sidebar" => "フォーカスサイドバーを展開",
        "Agent is stopped." => "Agent は停止しています。",
        "Agent is stopped. Right-click → Start agent" => {
            "Agent は停止しています。右クリック → Agent を起動"
        }
        "Restart agent" => "Agent を再起動",
        "Switch agent" => "Agent を切り替え",
        "Set model" => "モデルを設定",
        "Set model provider" => "モデルプロバイダを設定",
        "Set work-dir" => "work-dir を設定",
        "Set Code work-dir" => "Code work-dir を設定",
        "Rename subagent" => "サブ Agent の名前を変更",
        "Effort" => "推論強度",
        "Default effort" => "既定の強度",
        "Fast mode" => "Fast モード",
        "Default fast mode" => "既定の Fast モード",
        "Agent model" => "Agent モデル",
        "Agent model provider" => "Agent モデルプロバイダ",
        "Agent work-dir" => "Agent work-dir",
        "Code work-dir" => "Code work-dir",
        "None" => "なし",
        "Choose..." => "選択...",
        "MODEL (OPTIONAL)" => "モデル（任意）",
        "MODEL PROVIDER (OPTIONAL)" => "モデルプロバイダ（任意）",
        "WORK-DIR (OPTIONAL)" => "work-dir（任意）",
        "CODE WORK-DIR (OPTIONAL)" => "Code work-dir（任意）",
        "EFFORT (OPTIONAL)" => "推論強度（任意）",
        "FAST MODE (OPTIONAL)" => "Fast モード（任意）",
        "empty uses global default" => "空欄ならグローバル既定を使用",
        "empty passes no -c model_provider" => "空欄なら -c model_provider を渡しません",
        "empty uses workspace root" => "空欄なら workspace root を使用",
        "extra path lookup for Code" => "Code 用の追加パス検索ディレクトリ",
        "Agent model set" => "Agent モデルを設定しました",
        "Agent model override cleared" => "Agent モデル指定を解除しました",
        "Agent model provider set" => "Agent モデルプロバイダを設定しました",
        "Agent model provider override cleared" => "Agent モデルプロバイダ指定を解除しました",
        "Agent work-dir set" => "Agent work-dir を設定しました",
        "Agent work-dir override cleared" => "Agent work-dir 指定を解除しました",
        "Code work-dir set" => "Code work-dir を設定しました",
        "Code work-dir override cleared" => "Code work-dir 指定を解除しました",
        "Agent effort set" => "Agent 推論強度を設定しました",
        "Agent effort override cleared" => "Agent 推論強度指定を解除しました",
        "Agent fast mode set" => "Agent Fast モードを設定しました",
        "Agent fast mode override cleared" => "Agent Fast モード指定を解除しました",
        "Move to workspace" => "ワークスペースへ移動",
        "No other workspace" => "他のワークスペースなし",
        "Move left" => "左へ移動",
        "Move right" => "右へ移動",
        "Move to head" => "先頭へ移動",
        "Move to tail" => "末尾へ移動",
        "Saved markdown file" => "Markdown ファイルを保存しました",
        "Save failed" => "保存に失敗しました",
        "No recent Markdown diffs" => "最近の Markdown diff はありません",
        "Markdown diffs pasted to Agent" => "Markdown diff を Agent に貼り付けました",
        "Agent not ready; Markdown diffs copied" => "Agent 未準備。Markdown diff をコピーしました",
        "Helix executable `hx` was not found" => "Helix 実行ファイル `hx` が見つかりません",
        "Created markdown file" => "Markdown ファイルを作成しました",
        "Created folder" => "フォルダを作成しました",
        "Renamed item" => "項目名を変更しました",
        "Copied absolute path" => "絶対パスをコピーしました",
        "Copied relative path" => "相対パスをコピーしました",
        "Outline favorites only" => "お気に入りのみ表示",
        "Outline all files" => "すべてのファイルを表示",
        "Favorite added" => "お気に入りに追加しました",
        "Favorite removed" => "お気に入りを解除しました",
        "No recent Markdown files" => "最近の Markdown ファイルはありません",
        "Workflow step not found" => "ワークフロー step が見つかりません",
        "Workflow saved" => "ワークフローを保存しました",
        "Workflow save failed" => "ワークフロー保存に失敗しました",
        "New workflow project" => "ワークフロープロジェクトを作成",
        "Create root.md" => "root.md を作成",
        "Workflow updated" => "ワークフローを更新しました",
        "Workflow Update Failed" => "ワークフロー更新に失敗しました",
        "Agent will restart to apply the theme" => "テーマ適用のため Agent を再起動します",
        "Agent restarted with resume" => "Agent を resume 付きで再起動しました",
        "Agent restarted with a new session" => "Agent を新しい session で再起動しました",
        "No session to resume — started a new session" => {
            "再開できる session がないため、新しい session で起動しました"
        }
        "Agent resumed after theme switch" => "テーマ切替後に Agent を再開しました",
        "Restarted {count} terminal-backed session(s) for proxy changes" => {
            "プロキシ変更のため {count} 個のターミナル系セッションを再起動しました"
        }
        "Switched agent to {kind}" => "Agent を {kind} に切り替えました",
        "Session ID copied" => "Session ID をコピーしました",
        "Selection copied" => "選択した文字をコピーしました",
        "Could not copy through tmux" => "tmux 経由でコピーできませんでした",
        "Copied and pasted to agent" => "コピーして Agent に貼り付けました",
        "Copied, but agent terminal is unavailable" => {
            "コピーしましたが Agent ターミナルは利用できません"
        }
        "Confirm" => "確認",
        "Back" => "戻る",
        "Add Workspace Failed" => "ワークスペース追加に失敗しました",
        "Closing workspace..." => "ワークスペースを閉じています...",
        "Close Workspace Failed" => "ワークスペースを閉じられませんでした",
        "Subagent already exists in target workspace" => {
            "対象ワークスペースに同じサブ Agent が既に存在します"
        }
        "Screenshot failed: {error}" => "スクリーンショットに失敗しました: {error}",
        "Reveal Failed" => "表示に失敗しました",
        "Create Markdown Failed" => "Markdown 作成に失敗しました",
        "Create Folder Failed" => "フォルダ作成に失敗しました",
        "Rename Failed" => "名前変更に失敗しました",
        "Failed to open browser: {error}" => "ブラウザを開けませんでした: {error}",
        "Cannot resolve parent directory." => "親ディレクトリを解決できません。",
        "Toggle light/dark mode" => "ライト/ダークモードを切り替え",
        "Extra tools scan failed" => "外部ツールのスキャンに失敗しました",
        "No scripts" => "スクリプトなし",
        "processing..." => "処理中...",
        "loading..." => "読み込み中...",
        "value must be true or false" => "値は true または false である必要があります",
        "input" => "入力",
        "Interrupt" => "中断",
        "global" => "グローバル",
        "workspace" => "ワークスペース",
        "Automatic" => "自動",
        "Use default" => "既定を使用",
        "System font" => "システムフォント",
        "Monospace" => "等幅",
        "Proportional" => "プロポーショナル",
        "System fonts" => "システムフォント",
        "No matching system fonts" => "一致するシステムフォントはありません",
        "filter fonts" => "フォントを絞り込み",
        "filter fallback fonts" => "代替フォントを絞り込み",
        "Close" => "閉じる",
        "Pause workspace" => "作業領域を一時停止",
        "Cancel" => "キャンセル",
        "OK" => "OK",
        "NMK paused by you" => "NMK は手動で一時停止中",
        "Every M and K is stopped; nothing lands and no test starts" => {
            "すべての M と K は停止、マージもテストも始まらない"
        }
        "Pause this workspace? Every M and its K stop now, nothing lands and no test starts until you confirm the resume; a test already on a machine finishes." => {
            "この作業領域を一時停止しますか？すべての M とその K は今すぐ止まり、再開を確認するまでマージもテストも始まりません。テスト機で実行中のテストは最後まで走ります。"
        }
        "Role settings" => "ロール設定",
        "Project document" => "プロジェクト文書",
        "Repository document" => "リポジトリ文書",
        "Save and restart {agents} now?" => "保存して {agents} を今すぐ再起動しますか？",
        "Save and restart {agents} now? New session for {fresh}: the conversation does not go on." => {
            "保存して {agents} を今すぐ再起動しますか？{fresh} は新しいセッションになり、今の会話は続きません。"
        }
        "New session…" => "新しいセッション…",
        "Restart {id}? Its K stop with it; it brings back those on its open changes ({changes})." => {
            "{id} を再起動しますか？K も一緒に止まり、再開後に進行中の変更（{changes}）の K を呼び戻します。"
        }
        "Start {id} over in a new session? This conversation is not resumed again, its K stop with it; the new session gets its open changes ({changes}) as a Resume mail." => {
            "{id} を新しいセッションでやり直しますか？今の会話は再開されず、K も止まります。新しいセッションは進行中の変更（{changes}）を [恢复] メールで受け取ります。"
        }
        "Start {id} over in a new session? This conversation is not resumed again." => {
            "{id} を新しいセッションでやり直しますか？今の会話は再開されません。"
        }
        "Stop {id}? Its K stop with it, and nobody works on its open changes ({changes}) until it starts again." => {
            "{id} を停止しますか？K も止まり、再開するまで進行中の変更（{changes}）は誰も進めません。"
        }
        "just now" => "たった今",
        "{count} min ago" => "{count} 分前",
        "{count} h ago" => "{count} 時間前",
        "{count} d ago" => "{count} 日前",
        "Saving restarts the running agents it concerns, after asking" => {
            "保存すると、影響を受ける実行中の agent を確認のうえ再起動します"
        }
        "Inherit" => "継承",
        "Inherit ({value})" => "継承（{value}）",
        "empty inherits" => "空なら継承",
        "Global defaults" => "全体の既定",
        "Claude provider" => "Claude プロバイダー",
        "Actions" => "操作",
        _ => source,
    }
}
