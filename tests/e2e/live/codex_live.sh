#!/bin/sh
# The Codex environment of the live NMK checks L1 / L2 (docs/nmk-v2.md §9: real Codex always runs
# one provider, model gpt-6.2-sol unless $CODEX_LIVE_MODEL names another, effort high, fast mode). It writes an isolated CODEX_HOME:
#   config.toml  model_provider, model, model_reasoning_effort, service_tier = "fast", and only the
#                [model_providers.<provider>] table copied from ~/.codex/config.toml
#                no update question at startup: text typed into it updates the user's Codex
#   auth.json    copied from ~/.codex/auth.json when that table says requires_openai_auth = true
# Both files are 0600 in a 0700 folder. ~/.codex is only read; secrets are never printed.
# CODEX_LIVE_PROVIDER=openai is Codex's built-in provider: no table, auth.json copied. A copy that
# renews its login would end the user's own, so use it only while the token lasts well beyond the run.
# The provider is $CODEX_LIVE_PROVIDER, else the model_provider of ~/.codex/config.toml.
# Commands:
#   env [DIR]        write the home (default $NMK_LIVE_DIR/codex-home, NMK_LIVE_DIR defaulting to
#                    ~/.cache/gsdv-work/nmk-live) and print `CODEX_HOME=<dir>` (eval-able)
#   run [--] CMD…    write the default home and run CMD with CODEX_HOME exported
# It starts no Codex itself.
# Example: eval "export $(sh tests/e2e/live/codex_live.sh env)" -> codex talks to that provider.
set -eu
source_home=${CODEX_LIVE_SOURCE:-$HOME/.codex}
live=${NMK_LIVE_DIR:-$HOME/.cache/gsdv-work/nmk-live}

# Write the isolated home at $1. Example: write_home /tmp/ch -> /tmp/ch/config.toml (+ auth.json).
write_home() {
  home=$1
  source_config=$source_home/config.toml
  [ -f "$source_config" ] || { echo "codex_live: $source_config not found" >&2; exit 2; }
  # The top-level model_provider, before the first table header.
  provider=${CODEX_LIVE_PROVIDER:-$(awk -F'"' '
    /^[[:space:]]*\[/ { exit }
    /^[[:space:]]*model_provider[[:space:]]*=/ { print $2; exit }
  ' "$source_config")}
  [ -n "$provider" ] || { echo "codex_live: set CODEX_LIVE_PROVIDER; $source_config names no model_provider" >&2; exit 2; }
  # The [model_providers.<provider>] table: its header up to the next table header.
  needs_auth=
  [ "$provider" = openai ] && needs_auth=1
  block=$(awk -v head="[model_providers.$provider]" '
    /^[[:space:]]*\[/ { line = $0; sub(/[[:space:]]*(#.*)?$/, "", line); sub(/^[[:space:]]*/, "", line); inside = (line == head) }
    inside { print }
  ' "$source_config")
  [ -n "$block" ] || [ -n "$needs_auth" ] || { echo "codex_live: no [model_providers.$provider] in $source_config" >&2; exit 2; }
  mkdir -p "$home"
  chmod 700 "$home"
  umask 077
  {
    printf '%s\n' '# Written by tests/e2e/live/codex_live.sh for live NMK checks; do not edit.'
    printf '%s\n' "model_provider = \"$provider\"" "model = \"${CODEX_LIVE_MODEL:-gpt-6.2-sol}\"" \
      'model_reasoning_effort = "high"' 'service_tier = "fast"' 'check_for_update_on_startup = false' ''
    printf '%s\n' "$block"
  } >"$home/config.toml.new"
  mv "$home/config.toml.new" "$home/config.toml"
  if [ -n "$needs_auth" ] || printf '%s\n' "$block" | grep -Eq '^[[:space:]]*requires_openai_auth[[:space:]]*=[[:space:]]*true'; then
    [ -f "$source_home/auth.json" ] || { echo "codex_live: $provider needs $source_home/auth.json" >&2; exit 2; }
    cp "$source_home/auth.json" "$home/auth.json.new"
    mv "$home/auth.json.new" "$home/auth.json"
  fi
}

case ${1:-} in
  env)
    home=${2:-$live/codex-home}
    write_home "$home"
    printf 'CODEX_HOME=%s\n' "$(cd "$home" && pwd -P)"
    ;;
  run)
    shift
    [ "${1:-}" = -- ] && shift
    [ "$#" -gt 0 ] || { echo 'usage: codex_live.sh run [--] CMD…' >&2; exit 2; }
    write_home "$live/codex-home"
    CODEX_HOME=$(cd "$live/codex-home" && pwd -P)
    export CODEX_HOME
    exec "$@"
    ;;
  *)
    echo 'usage: codex_live.sh env [DIR] | run [--] CMD…' >&2
    exit 2
    ;;
esac
