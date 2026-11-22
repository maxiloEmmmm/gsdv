#!/usr/bin/env bash
# Live Panel demo: layout + progress + streaming chart + log via `::gsdv ` marker lines.
# Run inside gsdv:   gsdv watch -- bash examples/panel/bench.sh [steps] [delay-seconds]
# Outside gsdv it just prints its normal output (marker lines are stripped by watch).
set -euo pipefail

steps="${1:-20}"
pause="${2:-0.15}"

emit() { printf '::gsdv %s\n' "$(printf '%s' "$1" | tr -d '\n')"; }  # one event per line

emit '{"op":"layout","title":"Benchmark demo","layout":"right","blocks":[
{"type":"row","children":[
  {"id":"tput","type":"stat","label":"throughput","value":"—"},
  {"id":"p50","type":"stat","label":"p50 latency","value":"—"}]},
{"id":"progress","type":"progress","value":0,"label":"0 / '"$steps"'"},
{"id":"latency","type":"chart","height":10,"window":200,
 "spec":{"type":"line","encode":{"x":"case","y":"ms","color":"series"},
         "axis":{"x":{"title":"case"},"y":{"title":"ms"}}}},
{"id":"log","type":"log","lines":100}]}'

for i in $(seq 1 "$steps"); do
  # Deterministic numbers so output can be compared byte for byte.
  ms=$(( (i * 37) % 23 + 10 ))
  base=$(( (i * 11) % 7 + 8 ))
  emit "{\"op\":\"append\",\"id\":\"latency\",\"rows\":[{\"case\":$i,\"ms\":$ms,\"series\":\"new\"},{\"case\":$i,\"ms\":$((base + 9)),\"series\":\"old\"}]}"
  emit "{\"op\":\"set\",\"id\":\"progress\",\"value\":$i,\"max\":$steps,\"label\":\"$i / $steps\"}"
  emit "{\"op\":\"set\",\"id\":\"tput\",\"value\":\"$(( 900 + i * 3 )) MB/s\",\"tone\":\"good\"}"
  emit "{\"op\":\"set\",\"id\":\"p50\",\"value\":\"${ms} ms\"}"
  echo "case $i: ${ms}ms"
  emit "{\"op\":\"append\",\"id\":\"log\",\"lines\":[\"\\u001b[32mok\\u001b[0m case $i: ${ms}ms\"]}"
  sleep "$pause"
done
echo "benchmark finished: $steps cases"
