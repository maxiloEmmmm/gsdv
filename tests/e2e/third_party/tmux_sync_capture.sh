#!/bin/sh
# tmux 与应用的同步输出（DEC mode 2026）：tmux E2E 截屏（capture-pane）读的是 pane 的网格，字节到一半就是半帧。
# 论证（tests/e2e/fixtures/tmux_capture.rb / tmux_capture.sh 依赖这几条）：
# 1. 应用开了 2026、帧还没写完时，capture-pane 是半帧（上面是新行，下面是旧行），
#    同一条 tmux 命令里取的 #{synchronized_output_flag} 为 1。
# 2. 应用写完关掉 2026 后标志为 0，截屏是整帧。
# 3. 应用开了 2026 却停住不写，tmux 过一会儿（约 1 秒）自己清掉标志：标志只保护按时写完的帧。
# 私有 tmux server，结束时清理。示例：sh tests/e2e/third_party/tmux_sync_capture.sh
set -eu

socket="tmux-sync-capture-$$"
work=$(mktemp -d /tmp/tsc.XXXXXX)
trap 'tmux -L "$socket" kill-server 2>/dev/null || true; rm -rf "${work:?}"' EXIT INT TERM

# 标志与截屏取自同一条 tmux 命令。示例：snap -> "1\nnew1\nold2\n…"
snap() {
  tmux -L "$socket" display-message -p -t s:0.0 '#{synchronized_output_flag}' \; capture-pane -p -t s:0.0
}

# 轮询直到命令成功，最多约 10 秒。示例：wait_for test -e "$work/x"
wait_for() {
  n=0
  until "$@"; do
    n=$((n + 1))
    [ "$n" -lt 100 ] || { echo "FAIL: timed out: $*"; exit 1; }
    sleep 0.1
  done
}

# 应用：先画整帧 old1/old2；再开 2026、回到左上只写 new1，等 go 文件后写 new2 并关 2026；
# 最后开 2026 后不再写（stall），等 done 文件退出。
cat >"$work/app.sh" <<'SH'
printf '\033[?2026h\033[2J\033[Hold1\r\nold2\033[?2026l'
: >"$1/old"
printf '\033[?2026h\033[Hnew1'
: >"$1/half"
until [ -e "$1/go" ]; do sleep 0.05; done
printf '\r\nnew2\033[?2026l'
: >"$1/full"
until [ -e "$1/stall" ]; do sleep 0.05; done
printf '\033[?2026h'
: >"$1/stalled"
until [ -e "$1/done" ]; do sleep 0.05; done
SH
tmux -L "$socket" -f /dev/null new-session -d -s s -x 40 -y 5 "sh $work/app.sh $work"

wait_for test -e "$work/half"
# 2026 打开后 tmux 读到 new1 的时刻只能靠看网格：等 new1 出现。
wait_for sh -c "tmux -L $socket capture-pane -p -t s:0.0 | grep -q new1"
half=$(snap)
[ "$(printf '%s\n' "$half" | sed -n 1p)" = 1 ] || { echo "FAIL: flag not 1 mid-frame: $half"; exit 1; }
printf '%s\n' "$half" | sed -n 2,3p | tr '\n' ' ' | grep -q '^new1 old2 ' ||
  { echo "FAIL: mid-frame capture is not new1 over old2: $half"; exit 1; }
echo 'PASS 1: mid-frame capture-pane is half old, half new; synchronized_output_flag is 1 in the same command'

: >"$work/go"
wait_for test -e "$work/full"
wait_for sh -c "tmux -L $socket display-message -p -t s:0.0 '#{synchronized_output_flag}' | grep -qx 0"
full=$(snap)
printf '%s\n' "$full" | sed -n 1,3p | tr '\n' ' ' | grep -q '^0 new1 new2 ' ||
  { echo "FAIL: finished frame not whole: $full"; exit 1; }
echo 'PASS 2: after 2026 is reset the flag is 0 and the capture is the whole frame'

: >"$work/stall"
wait_for test -e "$work/stalled"
wait_for sh -c "tmux -L $socket display-message -p -t s:0.0 '#{synchronized_output_flag}' | grep -qx 1"
wait_for sh -c "tmux -L $socket display-message -p -t s:0.0 '#{synchronized_output_flag}' | grep -qx 0"
: >"$work/done"
echo 'PASS 3: an application that opens 2026 and stalls gets its flag cleared by tmux (the flag guards frames written in time)'
