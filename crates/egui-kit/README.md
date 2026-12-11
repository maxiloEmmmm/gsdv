# egui-kit

面向 egui 0.38 的一个 Cargo 包。宿主按需启用以下 feature。

| Feature | 入口 | 宿主用法 |
| --- | --- | --- |
| `markdown-editor` | `components::markdown_editor::MarkdownEditorState` | 每份文档保留一个编辑器状态。将正文和稳定的 widget ID 传给 `show`，用 `text_changed` 判断正文是否变更。磁盘重载走 `replace_document`，选区随文本映射。 |
| `virtual-list` | `helper::virtual_list::VirtualList` | 为每行提供唯一且稳定的 key。数据顺序变化时用 `replace_keys` 更新行序。传入 `ScrollArea` 和绘制行的闭包，或者在自定义布局里查询可见范围、测量行高和恢复锚点。 |
| `keys-badge` | `helper::keys_badge::{focus_before, update, paint}` | 可交互控件（图表、图示）右上角的键盘模式徽标：分配控件前记下焦点，分配后 `update`（徽标点击取得 / 让出焦点、Esc 退出、焦点锁），画完内容后 `paint`。点 / 拖控件本身不改焦点。 |
| `devtools` | `devtools::attach` 和 `egui-devtools` | 在宿主初始化时传入 egui Context 和回环地址，持有返回的 Server 到窗口关闭。CLI 操作桌面程序的主视口。 |

## 从终端操作运行中的 Gallery

在仓库根目录编译两个入口，然后打开 Modal 示例。

```sh
cargo build --manifest-path crates/egui-kit/Cargo.toml --features devtools --bin egui-devtools
cargo build --manifest-path crates/egui-antd/Cargo.toml --features devtools --bin antd-gallery
EGUI_KIT_DEVTOOLS_ADDR=127.0.0.1:0 target/debug/antd-gallery modal
```

Gallery 将实际监听地址输出到终端。在另一个终端设置 `addr` 为打印的地址，执行以下命令。

```sh
target/debug/egui-devtools "$addr" find 'Open modal'
target/debug/egui-devtools "$addr" click 'Open modal'
target/debug/egui-devtools "$addr" screenshot modal.png
target/debug/egui-devtools "$addr" key Escape
target/debug/egui-devtools "$addr" focus
target/debug/egui-devtools "$addr" trace 5s
```

`list` 列出有名称的可见控件，`find` 支持精确名称和 `#` 开头的控件 ID。同名时用 ID 点击。输出中的 `rect` 和 `hit_rect` 使用视口逻辑点，`hit X Y` 返回该位置实际悬停与覆盖的控件 ID。鼠标和键盘沿 egui 输入路径分发，PNG 由窗口渲染后端回读。每次使用 `text` 可向当前焦点输入已提交的文本。

`trace 5s` 被动观察五秒，也接受 `trace 500ms`。采样期间可以从另一个终端点击控件。输出按视口列出 `frames` 和 `passes`，同一帧可能包含多次布局。每个 pass 开始时读取 egui 收集的重绘请求，按文件、行号和原因汇总到 `causes`，请求次数最高的排在最前面。多个请求可能由同一个 pass 消化。没有请求记录的 pass 计入 `unattributed_passes`，例如系统唤醒窗口时。采样起止均由网络服务计时，完全空闲的主窗口会返回零帧。

Antd Table 的 “Variable row heights” 页面和 gsdv 的 Editor 页面分别使用列表与编辑器模块。
