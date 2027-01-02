#!/bin/sh
# `gsdv verify list|run|show` on a throwaway git repository: gsdv's own way (tests/e2e/ scripts
# and commands) and a workspace Makefile with its own verify-* targets. No gsdv runs beside it.
#
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; each has its own repository):
# list     names, `# resources:` joined with the deployment's, `# minutes:`; deploy is no test.
# scripts  deploy.sh once, each script once: pass, fail with its reason, no steps, nothing printed,
#          a whole script, commands; report.json, `show`, one log per script, exit status.
# deploy   a deployment that fails: every script test broken with its last lines, a command runs.
# hang     a script over its limit gets SIGTERM and cleans up, is broken; the next script runs and
#          still finds the server the deployment left; afterwards nothing of the run is left.
# stop     SIGTERM to `gsdv verify run`: it names who sent it, a test that had passed keeps its
#          result, the running one is broken and cleans up, no process is left, exit 1.
# parent   (Linux) started with PR_SET_PDEATHSIG, as agent programs start their commands: the end of
#          the thread that started it does not stop the run, the end of the process does.
# own      verify-list / verify-run of a Makefile that assigns the same variables itself: values
#          with spaces, quotes and `$` arrive unchanged; a test without a result when it exits
#          non-zero is broken, one that has its result keeps it.
# Example: sh tests/e2e/third_party/verify_scripts.sh [gsdv binary]
set -eu
here=$(cd "$(dirname "$0")" && pwd)
. "$here/../fixtures/e2e_cases.sh"
e2e_cases \
  list 'names, joined resources and minutes of tests/e2e; deploy.sh is no test' \
  scripts 'deploy once, scripts once: pass, fail, no steps, silent, whole script, commands; report, show, logs' \
  deploy 'a failed deployment breaks every script test, not a command' \
  hang 'over its limit: SIGTERM, cleanup, broken; the deployed server outlives it, not the run' \
  stop 'SIGTERM to gsdv verify run lets the script clean up and leaves no process' \
  parent 'Linux: the run outlives the thread that started it, not the process' \
  own 'the Makefile targets get spaces, quotes and $ unchanged; exit 2 breaks only the silent test'

[ "$#" -eq 0 ] || GSDV_E2E_BINARY=$1
export GSDV_E2E_BINARY="${GSDV_E2E_BINARY:-}"
gsdv=$(sh "$here/../fixtures/gsdv_binary.sh")

work=$(mktemp -d "${TMPDIR:-/tmp}/verify-scripts.XXXXXX")
work=$(cd "$work" && pwd -P)
trap 'rm -rf "${work:?}"' EXIT
trap 'exit 130' INT TERM
# Not the identity of whoever runs this script.
unset GSDV_WORKSPACE_DIR GSDV_AGENT_ID GSDV_HOOK_ENDPOINT GSDV_NMK_CMD_TIMEOUT_SECS
export GSDV_STORE_PATH="$work/store.json"

fail() {
  echo "FAIL: $*" >&2
  [ ! -f "$work/said" ] || sed 's/^/  | /' "$work/said" >&2
  exit 1
}

# A git repository with empty tests/e2e; the script goes on inside. Example: repo scripts.
repo() {
  root="$work/$1"
  mkdir -p "$root/tests/e2e"
  cd "$root"
  git init -q .
}

# Write an executable script from stdin. Example: script tests/e2e/tasks.sh <<'END'.
script() {
  { echo '#!/bin/sh'; cat; } > "$1"
  chmod +x "$1"
}

# Run gsdv with its output in $work/said; $status is its exit status.
# Example: said verify run tasks -> status 0.
said() {
  status=0
  "$gsdv" "$@" > "$work/said" 2>&1 || status=$?
}

# Require a value of the report of the last run ($out). Example: report '.tests.tasks.result' pass.
report() {
  got=$(jq -r "$1" "$out/report.json") || fail "$1: no report"
  case "$got" in
    $2) ;;
    *) fail "$1 is '$got', not '$2'" ;;
  esac
}

# Require the last output to have a text. Example: has '失败 tasks/重名被拒绝'.
has() { grep -qF -- "$1" "$work/said" || fail "no '$1' in the output"; }

# Two tests as tests/e2e/tasks.sh; the second fails.
tasks() {
  script tests/e2e/tasks.sh <<'END'
# resources: svc-a:shared,svc-b
# minutes: 2
echo "run ${MACHINE:-here} $HOLDER ${GSDV_STORE_PATH:-clean}" >> "$OUT/runs"
echo 'starting todo-server'
echo '{"test": "重启后还在", "step": "重启"}'
touch "$TMPDIR/scratch"; echo "$TMPDIR" > "$OUT/tmpdir"
sleep 0.3
echo '{"test": "重启后还在", "step": "检查"}'
echo '{"test": "重启后还在", "metric": "启动用时", "value": 1.2, "unit": "s", "better": "lower"}'
echo '{"test": "重启后还在", "result": "pass"}'
echo '{"test": "重名被拒绝", "step": "创建"}'
echo 'on stderr' >&2
echo '{"test": "重名被拒绝", "result": "fail", "reason": "任务少了 3 个"}'
END
}

if e2e_case list; then
  repo list
  tasks
  mkdir -p tests/e2e/ui tests/e2e/.hidden
  printf '# resources: svc-c\n# minutes: 5\n' > tests/e2e/deploy.sh
  echo 'true' > tests/e2e/ui/首屏.sh
  echo 'true' > tests/e2e/.hidden/no.sh
  echo 'notes' > tests/e2e/notes.md
  said verify list
  [ "$status" = 0 ] || fail "list exited $status"
  want='[{"name":"tasks","resources":{"svc-a":"shared","svc-b":"exclusive","svc-c":"exclusive"},"minutes":2},{"name":"ui/首屏"}]'
  [ "$(jq -sc . "$work/said")" = "$want" ] || fail "list"
  echo 'PASS list'
fi

if e2e_case scripts; then
  repo scripts
  tasks
  echo 'echo deployed >> "$OUT/deploys"; sleep 0.2' > tests/e2e/deploy.sh
  # No executable bit: sh runs it.
  echo 'echo "{\"test\": \"首屏\", \"result\": \"pass\"}"' > tests/e2e/ui.sh
  out="$work/scripts-out"
  said verify run tasks/重启后还在 tasks/重名被拒绝 tasks/没有这个 ui/首屏 tasks 'test -d tests && echo ok' 'echo why; exit 3' todo-check --machine lab1 --out "$out"
  [ "$status" = 1 ] || fail "run with failing tests exited $status"
  [ "$(cat "$out/deploys")" = deployed ] || fail 'deployed more than once'
  [ "$(cat "$out/runs")" = 'run lab1 scripts clean' ] || fail "the script's runs: $(cat "$out/runs")"
  [ ! -e "$(cat "$out/tmpdir")" ] || fail 'the TMPDIR is still there'
  report '.stages[0].name' deploy
  report '.tests["tasks/重启后还在"].result' pass
  report '.tests["tasks/重启后还在"].steps | map(.name) | join(",")' '重启,检查'
  report '.tests["tasks/重启后还在"].steps[0].ms >= 250' true
  report '.tests["tasks/重启后还在"].metrics[0].value' 1.2
  report '.tests["tasks/重名被拒绝"] | .result + .reason' 'fail任务少了 3 个'
  report '.tests["tasks/没有这个"] | .result + .reason' 'broken没有给出结果*脚本打出的测试：*'
  report '.tests["ui/首屏"] | .result + .reason' 'fail没有打步骤：*{"test":"首屏","step":"…"}'
  report '.tests["tasks"] | .result + .reason' 'failtasks/重名被拒绝：任务少了 3 个'
  report '.tests["test -d tests && echo ok"].result' pass
  report '.tests["echo why; exit 3"] | .result + .reason' 'failexit status: 3：*why'
  report '.tests["todo-check"] | .result + .reason' 'broken没有叫 todo-check 的脚本，也没有这条命令*'
  has '{"test":"tasks/重启后还在","step":"重启"}'
  has '失败 tasks/重名被拒绝'
  grep -q 'on stderr' "$out/tasks.log" || fail 'tasks.log has no stderr'
  said verify show "$out"
  has '通过 tasks/重启后还在'
  said verify show "$out" tasks/重启后还在
  has '启动用时 1.2 s'
  has "日志：$out/tasks.log"
  said verify show "$out" 'echo why; exit 3'
  has "日志：$out/echo-why"
  said verify run tasks/重启后还在 --out "$out"
  [ "$status" = 0 ] || fail "a passing run exited $status"
  report '.tests | keys | join(",")' 'tasks/重启后还在'
  echo 'PASS scripts'
fi

if e2e_case deploy; then
  repo deploy
  tasks
  echo 'echo "disk full"; exit 4' > tests/e2e/deploy.sh
  out="$work/deploy-out"
  said verify run tasks/重启后还在 tasks true --out "$out"
  [ "$status" = 1 ] || fail "exited $status"
  report '.tests["tasks/重启后还在"] | .result + .reason' 'broken部署失败：exit status: 4：*disk full'
  report '.tests.tasks.result' broken
  report '.tests.true.result' pass
  [ ! -e "$out/runs" ] || fail 'a script ran on a failed deployment'
  echo 'PASS deploy'
fi

if e2e_case hang; then
  repo hang
  # The deployment leaves a server on this computer that keeps its output open.
  cat > tests/e2e/deploy.sh <<'END'
(while :; do echo tick; sleep 0.2; done) &
echo $! > "$OUT/server"
END
  cat > tests/e2e/hanging.sh <<'END'
trap 'sleep 0.5; echo cleaned > "$OUT/cleaned"; exit 1' TERM
echo '{"test": "早的", "step": "等"}'
echo '{"test": "早的", "result": "pass"}'
echo '{"test": "卡住", "step": "等"}'
sleep 600
END
  cat > tests/e2e/next.sh <<'END'
echo '{"test": "服务还在", "step": "看进程"}'
kill -0 "$(cat "$OUT/server")" && echo '{"test": "服务还在", "result": "pass"}'
END
  out="$work/hang-out"
  status=0
  GSDV_NMK_CMD_TIMEOUT_SECS=3 "$gsdv" verify run hanging/早的 hanging/卡住 next/服务还在 --out "$out" > "$work/said" 2>&1 || status=$?
  [ "$status" = 1 ] || fail "exited $status"
  report '.tests["hanging/早的"].result' pass
  report '.tests["hanging/卡住"] | .result + .reason' 'broken超过 3 秒没有结束*'
  report '.tests["next/服务还在"].result' pass
  [ -e "$out/cleaned" ] || fail 'the hanging script could not clean up'
  ! kill -0 "$(cat "$out/server")" 2>/dev/null || fail 'the deployed server outlived the run'
  echo 'PASS hang'
fi

if e2e_case stop; then
  repo stop
  cat > tests/e2e/first.sh <<'END'
echo '{"test": "早的", "result": "pass"}'
END
  cat > tests/e2e/long.sh <<'END'
trap 'echo cleaned > "$OUT/cleaned"; echo "{\"test\": \"长的\", \"result\": \"fail\"}"; exit 1' TERM
echo $$ > "$OUT/pid"
sleep 600
END
  out="$work/stop-out"
  "$gsdv" verify run first long/长的 --out "$out" > "$work/said" 2>&1 &
  runner=$!
  tries=0
  until [ -s "$out/pid" ]; do
    tries=$((tries + 1))
    [ "$tries" -lt 100 ] || fail 'the script did not start'
    sleep 0.1
  done
  kill -TERM "$runner"
  status=0
  wait "$runner" || status=$?
  [ "$status" = 1 ] || fail "exited $status"
  has 'the run was stopped'
  report '.tests["first/早的"].result' pass
  report '.tests["long/长的"] | .result + .reason' 'brokenthe run was stopped'
  has "收到 SIGTERM（来自进程 $$："
  [ -e "$out/cleaned" ] || fail 'the script could not clean up'
  ! kill -0 "$(cat "$out/pid")" 2>/dev/null || fail 'the script outlived the run'
  echo 'PASS stop'
fi

if e2e_case parent && [ "$(uname)" != Linux ]; then
  echo 'SKIP parent: PR_SET_PDEATHSIG is Linux only'
elif e2e_case parent; then
  repo parent
  cat > tests/e2e/long.sh <<'END'
trap 'echo cleaned > "$OUT/cleaned"; exit 1' TERM
echo '{"test": "长的", "step": "等"}'
echo $$ > "$OUT/pid"
for _ in $(seq "$(cat ticks)"); do sleep 0.1; done
echo '{"test": "长的", "result": "pass"}'
END
  # Start the run in a thread that ends once the test runs; then wait for the run, or end as well.
  cat > start.py <<'END'
import ctypes, os, signal, subprocess, sys, threading, time
gsdv, out, then = sys.argv[1:]
libc = ctypes.CDLL(None)
runs = []
def start():
    said = open(out + ".said", "w")
    runs.append(subprocess.Popen([gsdv, "verify", "run", "long/长的", "--out", out], stdout=said,
        stderr=said, preexec_fn=lambda: libc.prctl(1, signal.SIGTERM)))
    while not os.path.exists(out + "/pid"):
        time.sleep(0.05)
thread = threading.Thread(target=start)
thread.start()
thread.join()
if then == "wait":
    sys.exit(runs[0].wait())
END
  out="$work/thread-out"
  echo 20 > ticks
  status=0
  python3 start.py "$gsdv" "$out" wait || status=$?
  cp "$out.said" "$work/said"
  [ "$status" = 0 ] || fail "the end of a thread stopped the run: $status"
  report '.tests["long/长的"].result' pass
  out="$work/process-out"
  echo 6000 > ticks
  python3 start.py "$gsdv" "$out" leave
  tries=0
  until [ -s "$out/report.json" ]; do
    tries=$((tries + 1))
    [ "$tries" -lt 100 ] || fail 'the run outlived the process that started it'
    sleep 0.1
  done
  cp "$out.said" "$work/said"
  has '已经退出，停止中'
  report '.tests["long/长的"] | .result + .reason' 'brokenthe run was stopped'
  [ -e "$out/cleaned" ] || fail 'the script could not clean up'
  echo 'PASS parent'
fi

if e2e_case own; then
  repo own
  cat > Makefile <<'END'
DIR = nowhere
OUT = nowhere
verify-list:
	@echo 'listing'
	@printf '{"name": "重启后还在", "minutes": 1}\n{"name": "$$HOME 的任务"}\n'
verify-run:
	@printf '%s\n' "$$DIR" "$$TESTS" "$$MACHINE" "$$PEERS" "$$TAKES" "$$HOLDER" > "$$OUT/got"
	@echo '{"stage": "deploy"}'
	@echo '{"test": "重启后还在", "step": "重启"}'
	@echo '{"test": "重启后还在", "result": "suspect", "reason": "慢了一点"}'
	@echo '{"end": true, "run": "r81"}'
	@echo 'lab1 went away'; exit 2
verify-show:
	@echo "$$RUN"
END
  printf '## gsdv\n\n反复验证：工作区 Makefile（自带）\n' > AGENTS.md
  code="$work/it's \$HOME \"code\" \$(pwd)"
  mkdir -p "$code"
  out="$work/own \$out"
  said verify list --dir "$code"
  [ "$(jq -rR 'fromjson? | .name' "$work/said" | tr '\n' ,)" = '重启后还在,$HOME 的任务,' ] || fail 'list'
  said verify run 重启后还在 '$HOME 的任务' --machine lab1 --takes svc-a:shared --machine lab2 --machine lab3 --dir "$code" --out "$out"
  [ "$status" = 1 ] || fail "exited $status"
  printf '%s\n' "$code" '重启后还在,$HOME 的任务' lab1 lab2,lab3 svc-a:shared own | cmp -s - "$out/got" || fail "the target got: $(cat "$out/got")"
  report '.run' r81
  report '.tests["重启后还在"] | .result + .reason' 'suspect慢了一点'
  report '.tests["$HOME 的任务"] | .result + .reason' 'broken*lab1 went away*'
  said verify show "$out" 重启后还在
  has "日志：$out/verify.log"
  said verify run 重名被拒绝 --dir "$code"
  has '没测成 重名被拒绝'
  [ "$status" = 1 ] || fail "an unknown test exited $status"
  echo 'PASS own'
fi
