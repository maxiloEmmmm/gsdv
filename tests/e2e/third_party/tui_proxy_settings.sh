#!/usr/bin/env bash
# Verifies that TUI proxy settings persist and restart open Agent PTYs with the new environment, and that
# the switches for what Codex brings along show and change its own config.toml.
# Example: bash tests/e2e/third_party/tui_proxy_settings.sh target/release/gsdv
set -euo pipefail
source "$(dirname "$0")/../fixtures/tui_quick_action.sh"

repo_root="$(cd "$(dirname "$0")/../../.." && pwd)"
binary="${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}"
binary="$(realpath "$binary")"
tmp_dir="$(mktemp -d "${TMPDIR:-/tmp}/gsdv-tui-proxy.XXXXXX")"
test_home="$tmp_dir/home"
workspace="$tmp_dir/workspace"
store="$tmp_dir/store.json"
env_log="$tmp_dir/agent-env.log"
socket_name="gsdv-tui-proxy-$$"
session_name="proxy"
target="$session_name:0.0"

# Stops only this test's isolated tmux server and process tree.
cleanup() {
  pane_pid="$(tmux -L "$socket_name" list-panes -t "$target" -F '#{pane_pid}' 2>/dev/null | head -n 1 || true)"
  if [[ -n "$pane_pid" ]]; then
    pkill -TERM -P "$pane_pid" 2>/dev/null || true
    kill "$pane_pid" 2>/dev/null || true
  fi
  tmux -L "$socket_name" kill-server >/dev/null 2>&1 || true
  rm -rf -- "$tmp_dir"
}
trap cleanup EXIT

mkdir -p "$test_home/bin" "$test_home/.codex" "$workspace"
codex_config="$test_home/.codex/config.toml"
printf '%s\n' '# mine' '[features]' 'hooks = true # keep' '' '[[skills.config]]' 'name = "openai-docs"' 'enabled = false' >"$codex_config"
chmod 600 "$codex_config"
cat >"$test_home/bin/codex" <<'SH'
#!/bin/sh
printf 'all_proxy=%s|http_proxy=%s|https_proxy=%s|no_proxy=%s\n' \
  "${all_proxy-}" "${http_proxy-}" "${https_proxy-}" "${no_proxy-}" >>"$E2E_ENV_LOG"
printf 'proxy settings fixture ready\n'
while :; do
  sleep 1
done
SH
chmod +x "$test_home/bin/codex"

jq -n \
  --arg path "$workspace" \
  '{
    active: 0,
    default_agent_kind: "codex",
    runtime_settings: {remote_server_enabled: false},
    workspaces: [{
      path: $path,
      agent_kind: "codex",
      agent_id: "proxy-settings-agent"
    }]
  }' >"$store"

tmux -L "$socket_name" new-session -d -x 120 -y 40 -s "$session_name" \
  "cd '$workspace' && exec env HOME='$test_home' GSDV_STORE_PATH='$store' PATH='$test_home/bin:$PATH' E2E_ENV_LOG='$env_log' all_proxy= http_proxy= https_proxy= no_proxy= '$binary' tui --fps 60"

for _ in $(seq 1 300); do
  if [[ -s "$env_log" ]] && tmux_capture "$socket_name" "$target" | grep -F '[Ctrl+Q]' >/dev/null; then
    break
  fi
  sleep 0.02
done
[[ -s "$env_log" ]] || {
  echo 'FAIL: fake Agent did not start' >&2
  exit 1
}
tmux_capture "$socket_name" "$target" | grep -F '[Ctrl+Q]' >/dev/null || {
  echo 'FAIL: TUI main view did not become ready' >&2
  exit 1
}

# Open Settings in the quick-action palette and verify the first settings surface.
tui_quick_action "$socket_name" "$target" Settings
for _ in $(seq 1 200); do
  pane="$(tmux_capture "$socket_name" "$target")"
  if grep -F 'Network Proxy' <<<"$pane" >/dev/null && grep -F 'Additional no_proxy' <<<"$pane" >/dev/null; then
    break
  fi
  sleep 0.02
done
pane="$(tmux_capture "$socket_name" "$target")"
for label in 'Network Proxy' 'Enable proxy' 'Proxy URL' 'Mirror protocol' 'Additional no_proxy' 'Web password' \
  'Codex extras' 'for new chats' 'Plugins ' 'openai-docs' 'skill-creator' 'skill-installer' 'imagegen ' 'Skill texts '; do
  grep -F "$label" <<<"$pane" >/dev/null || {
    printf 'FAIL: proxy form is missing %s\n%s\n' "$label" "$pane" >&2
    exit 1
  }
done

# Enable proxy, fill both text values, enable protocol mirroring, set a web password, then submit.
tmux -L "$socket_name" send-keys -t "$target" Right
tmux -L "$socket_name" send-keys -t "$target" Tab
tmux -L "$socket_name" send-keys -t "$target" -l 'socks5://127.0.0.1:7891'
tmux -L "$socket_name" send-keys -t "$target" Tab Right Tab
tmux -L "$socket_name" send-keys -t "$target" -l '.internal,10.0.0.0/8'
tmux -L "$socket_name" send-keys -t "$target" Tab 0000
tmux -L "$socket_name" send-keys -t "$target" Enter

for _ in $(seq 1 400); do
  if [[ "$(wc -l <"$env_log")" -ge 2 ]] \
    && jq -e '
      .network_settings.proxy_enabled == true and
      .network_settings.proxy == "socks5://127.0.0.1:7891" and
      .network_settings.no_proxy == ".internal,10.0.0.0/8" and
      .network_settings.mirror_proxy_protocol == true and
      .runtime_settings.remote_server_password == "0000"
    ' "$store" >/dev/null 2>&1; then
    break
  fi
  sleep 0.025
done

jq -e '
  .network_settings.proxy_enabled == true and
  .network_settings.proxy == "socks5://127.0.0.1:7891" and
  .network_settings.no_proxy == ".internal,10.0.0.0/8" and
  .network_settings.mirror_proxy_protocol == true and
  .runtime_settings.remote_server_password == "0000"
' "$store" >/dev/null || {
  echo 'FAIL: TUI settings were not persisted' >&2
  jq '.network_settings, .runtime_settings' "$store" >&2 || true
  exit 1
}

[[ "$(wc -l <"$env_log")" -ge 2 ]] || {
  echo 'FAIL: open Agent did not restart after proxy settings changed' >&2
  exit 1
}
last_env="$(tail -n 1 "$env_log")"
[[ "$last_env" == 'all_proxy=socks5://127.0.0.1:7891|http_proxy=http://127.0.0.1:7891|https_proxy=http://127.0.0.1:7891|no_proxy=192.168.0.0/16,127.0.0.1/8,.internal,10.0.0.0/8' ]] || {
  printf 'FAIL: restarted Agent received wrong proxy environment\n%s\n' "$last_env" >&2
  exit 1
}

[[ "$(head -3 "$codex_config")" == $'# mine\n[features]\nhooks = true # keep' ]] && ! grep -F plugins "$codex_config" >/dev/null || {
  echo 'FAIL: saving the proxy alone changed the configuration of Codex' >&2
  exit 1
}

# The second button turns everything off but the images.
tui_quick_action "$socket_name" "$target" Settings
for _ in $(seq 1 200); do
  pane="$(tmux_capture "$socket_name" "$target")"
  grep -F '[Save, imagegen only]' <<<"$pane" >/dev/null && break
  sleep 0.02
done
printf '%s\n' "$pane"
read -r row column < <(awk '{ at = index($0, "[Save, imagegen only]"); if (at) print NR, at + 3 }' <<<"$pane")
tmux -L "$socket_name" send-keys -t "$target" -l "$(printf '\033[<0;%d;%dM' "$column" "$row")"
tmux -L "$socket_name" send-keys -t "$target" -l "$(printf '\033[<0;%d;%dm' "$column" "$row")"
for _ in $(seq 1 200); do
  grep -F 'plugins = false' "$codex_config" >/dev/null && break
  sleep 0.02
done
cat "$codex_config"
[[ "$(head -5 "$codex_config")" == $'# mine\n[features]\nhooks = true # keep\nplugins = false\nomit_skill_descriptions = false' ]] \
  && [[ "$(grep -c 'enabled = false' "$codex_config")" == 3 ]] \
  && ! grep -F imagegen "$codex_config" >/dev/null \
  && [[ "$(ls -l "$codex_config" | cut -c1-10)" == '-rw-------' ]] || {
  echo 'FAIL: the configuration of Codex is not what was asked for' >&2
  exit 1
}

printf 'PASS: TUI proxy settings persisted and restarted the Agent with the new environment\n'
