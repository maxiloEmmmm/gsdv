#!/usr/bin/env bash
# Compare macOS launch latency for the installed hook binary and two isolated copies.
# Example: bash tests/e2e/third_party/gsdv_hook_macos.sh target/release/gsdv 125
set -euo pipefail

[[ $(uname -s) == Darwin ]] || { echo "This comparison requires macOS." >&2; exit 1; }
repo_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)
binary=${1:-"$repo_root/target/release/gsdv"}
seconds=${2:-125}
[[ -x "$binary" ]] || { echo "Missing executable: $binary" >&2; exit 1; }
probe_dir=$(mktemp -d)
trap 'rm -rf "$probe_dir"' EXIT
cp "$binary" "$probe_dir/control"
cp "$binary" "$probe_dir/signed"
codesign --force --sign - "$probe_dir/signed"
codesign --verify --strict "$probe_dir/signed"

# Start all three lanes together. A successful PostModelRequest exercises the real binary
# and stdin path while leaving the desktop session's agent state alone.
ruby - "$seconds" "$binary" "$probe_dir/control" "$probe_dir/signed" <<'RUBY'
duration = Integer(ARGV.shift)
abort 'Provide a positive duration in seconds.' unless duration.positive?
clock = -> { Process.clock_gettime(Process::CLOCK_MONOTONIC) }
deadline = clock.call + duration
workers = ARGV.zip(%w[original copy signed]).map do |path, name|
  fork do
    measurements = []
    loop do
      input, writer = IO.pipe
      started = clock.call
      pid = spawn(File.expand_path(path), 'agent-status-hook', in: input, out: File::NULL)
      input.close
      writer.puts('{"hook_event_name":"PostModelRequest","status":"completed"}')
      writer.close
      _, status = Process.wait2(pid)
      abort "#{name} exited with #{status}" unless status.success?
      measurements << (clock.call - started)
      break if clock.call >= deadline
      sleep 0.8
    end
    slow = measurements.count { |seconds| seconds >= 5 }
    puts "%s calls=%d over_5s=%d max_ms=%.1f" % [name, measurements.size, slow, measurements.max * 1000]
    exit(name == 'signed' && slow.positive? ? 1 : 0)
  end
end
exit(workers.map { |pid| Process.wait2(pid).last.success? }.all? ? 0 : 1)
RUBY
