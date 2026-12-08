import { ref } from "vue";

// The native workspace snapshot supplies the global language to every remote view.
export const language = ref("english");
const tags = { english: "en", chinese: "zh-CN", japanese: "ja" };
const messages = new Map([
  ["GSDV Remote", ["GSDV 远程工作区", "GSDV リモート"]],
  ["Spotlight mode", ["专注模式", "集中モード"]],
  ["Spotlight rank mode", ["等级模式", "ランクモード"]],
  ["Exit spotlight mode", ["退出专注模式", "集中モードを終了"]],
  ["Expand spotlight sidebar", ["展开专注侧栏", "集中サイドバーを展開"]],
  ["Collapse spotlight sidebar", ["收起专注侧栏", "集中サイドバーを折りたたむ"]],
  ["Spotlight agents", ["专注 Agent", "集中モードの Agent"]],
  ["Load 100 earlier records", ["加载前 100 条记录", "以前の記録を100件読み込む"]],
  ["Questions", ["问题", "質問"]],
  ["Submit", ["提交", "送信"]],
  ["Multiple", ["多选", "複数選択"]],
  ["Preview", ["预览", "プレビュー"]],
  ["Answer", ["回答", "回答"]],
  ["Answer {name}", ["回答“{name}”", "「{name}」への回答"]],
  ["Close {name}", ["关闭“{name}”", "「{name}」を閉じる"]],
  ["Preparing...", ["准备中…", "準備中…"]],
  ["Sending...", ["发送中…", "送信中…"]],
  ["Submitted", ["已提交", "送信済み"]],
  ["Tools ({count})", ["工具（{count}）", "ツール（{count}）"]],
  ["Open workspaces", ["打开工作区", "ワークスペースを開く"]],
  ["No agent selected", ["尚未选择 Agent", "Agent が選択されていません"]],
  ["Open agents", ["已打开的 Agent", "開いている Agent"]],
  ["Agent session output", ["Agent 会话输出", "Agent セッションの出力"]],
  ["Agent is responding", ["Agent 正在回复", "Agent が応答中"]],
  ["Select an agent from the workspace drawer.", ["请从工作区侧栏选择 Agent。", "ワークスペース一覧から Agent を選んでください。"]],
  ["Terminal keys", ["终端按键", "ターミナルキー"]],
  ["Select image", ["选择图片", "画像を選択"]],
  ["Agent input", ["Agent 输入", "Agent への入力"]],
  ["Send input to the selected agent", ["向选中的 Agent 发送消息", "選択した Agent に入力を送信"]],
  ["Send input", ["发送输入", "入力を送信"]],
  ["Workspaces", ["工作区", "ワークスペース"]],
  ["Workspace tree", ["工作区目录树", "ワークスペースツリー"]],
  ["Loading workspaces...", ["正在加载工作区…", "ワークスペースを読み込み中…"]],
  ["No workspaces", ["暂无工作区", "ワークスペースがありません"]],
  ["col {index}", ["第 {index} 列", "列 {index}"]],
  ["row {index}", ["第 {index} 行", "行 {index}"]],
  ["Up", ["上", "上"]],
  ["Down", ["下", "下"]],
  ["Left", ["左", "左"]],
  ["Right", ["右", "右"]],
  ["Escape", ["退出键", "エスケープ"]],
  ["Enter", ["回车", "エンター"]],
  ["Image", ["图片", "画像"]],
  ["busy", ["忙碌", "処理中"]],
  ["idle", ["空闲", "待機中"]],
  ["unknown", ["未知", "不明"]],
  ["stopped", ["已停止", "停止中"]],
  ["dis", ["已断开", "切断"]],
  ["Received invalid workspace metadata.", ["收到的工作区信息无效。", "ワークスペース情報が無効です。"]],
  ["Workspace metadata connection failed.", ["工作区信息连接失败。", "ワークスペース情報に接続できませんでした。"]],
  ["Connecting to agent session...", ["正在连接 Agent 会话…", "Agent セッションに接続中…"]],
  ["Reconnecting to agent session...", ["正在重新连接 Agent 会话…", "Agent セッションに再接続中…"]],
  ["Loading agent session...", ["正在加载 Agent 会话…", "Agent セッションを読み込み中…"]],
  ["Agent session connected.", ["Agent 会话已连接。", "Agent セッションに接続しました。"]],
  ["Agent session connection failed.", ["Agent 会话连接失败。", "Agent セッションへの接続に失敗しました。"]],
  ["Agent session disconnected.", ["Agent 会话已断开。", "Agent セッションが切断されました。"]],
  ["Waiting for session id...", ["正在等待会话 ID…", "セッション ID を待機中…"]],
  ["Waiting for the next prompt...", ["正在等待下一条消息…", "次の入力を待機中…"]],
  ["Agent session is not connected.", ["Agent 会话尚未连接。", "Agent セッションに接続していません。"]],
  ["Agent terminal is not connected.", ["Agent 终端尚未连接。", "Agent ターミナルに接続していません。"]],
  ["You", ["你", "あなた"]],
  ["Reasoning", ["思考", "推論"]],
  ["Tool result", ["工具结果", "ツールの結果"]],
  ["Tool error", ["工具错误", "ツールエラー"]],
  ["Tool call", ["工具调用", "ツール呼び出し"]],
  ["Context compacted", ["上下文已压缩", "コンテキストを圧縮しました"]],
  ["Answers submitted", ["回答已提交", "回答を送信しました"]],
  ["image file read failed", ["读取图片失败", "画像を読み込めませんでした"]],
  ["invalid image data url", ["图片数据地址无效", "画像データの URL が無効です"]],
  ["Invalid session frame.", ["会话数据帧无效。", "セッションのフレームが無効です。"]],
  ["Invalid session metadata.", ["会话信息无效。", "セッション情報が無効です。"]],
  ["Session range changed.", ["会话记录范围已变化。", "セッション履歴の範囲が変わりました。"]],
  ["Session connection is unavailable.", ["会话连接不可用。", "セッションに接続できません。"]],
  ["workspace api failed: {status}", ["工作区请求失败（{status}）", "ワークスペースの取得に失敗しました（{status}）"]],
  ["spotlight rank mode failed: {status}", ["更新专注等级模式失败（{status}）", "ランクモードの更新に失敗しました（{status}）"]],
  ["input api failed: {status}", ["发送输入失败（{status}）", "入力の送信に失敗しました（{status}）"]],
  ["image api failed: {status}", ["发送图片失败（{status}）", "画像の送信に失敗しました（{status}）"]],
  ["Retrying...", ["正在重试…", "再試行中…"]],
]);

/** Apply the host setting to the document, e.g. japanese -> ja. */
export function setLanguage(value) {
  language.value = Object.hasOwn(tags, value) ? value : "english";
  document.documentElement.lang = tags[language.value];
  document.title = t("GSDV Remote");
}

/** Render an interface label; inserted names stay verbatim, e.g. Close {name} with a tab title. */
export function t(source, values) {
  const pair = messages.get(source);
  const label = (language.value === "chinese" ? pair?.[0] : language.value === "japanese" ? pair?.[1] : source) ?? source;
  return values ? label.replace(/\{(\w+)\}/g, (match, key) => values[key] ?? match) : label;
}
