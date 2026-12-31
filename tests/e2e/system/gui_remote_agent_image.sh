#!/bin/sh
# Verify the remote Agent image API against the native macOS GUI: POST /api/agent/image with a PNG
# puts the image on the window clipboard and then writes the paste key (Ctrl+V, 0x16) to the Agent
# PTY, answering 200; a malformed image is refused with 400. The stub Agent records raw PTY bytes.
# The user's text clipboard is saved before and restored after (the test copies an image).
# Example: sh tests/e2e/system/gui_remote_agent_image.sh target/debug/gsdv
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require 'net/http'
require 'base64'
require 'zlib'

# Poll a condition that crosses the app event loop. Example: the agent recorded Ctrl+V.
def wait_for(description, seconds = 40)
  deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + seconds
  loop do
    value = yield
    return value if value
    abort "timed out waiting for #{description}" if Process.clock_gettime(Process::CLOCK_MONOTONIC) >= deadline
    sleep 0.2
  end
end

# A solid 4x4 RGBA PNG. Example: png -> "\x89PNG...".
def png
  chunk = ->(type, data) { [data.bytesize].pack('N') + type + data + [Zlib.crc32(type + data)].pack('N') }
  rows = ("\x00" + "\xFF\x00\xFF\xFF".b * 4) * 4
  "\x89PNG\r\n\x1a\n".b + chunk.('IHDR', [4, 4, 8, 6, 0, 0, 0].pack('NNCCCCC')) +
    chunk.('IDAT', Zlib::Deflate.deflate(rows.b)) + chunk.('IEND', '')
end

# The login as shipped, for HTTP Basic.
LOGIN = {'Authorization' => "Basic #{['admin:123123'].pack('m0')}"}.freeze

# POST JSON to the remote API. Example: post('/api/agent/image', {...}) -> Net::HTTPResponse.
def post(path, body)
  Net::HTTP.start('127.0.0.1', @port) do |http|
    http.post(path, JSON.generate(body), LOGIN.merge('Content-Type' => 'application/json'))
  end
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
abort 'requires a macOS GUI session' unless RUBY_PLATFORM.include?('darwin')
saved_clipboard = IO.popen(['pbpaste'], &:read)
@port = 21_000 + Process.pid % 2000
Dir.mktmpdir('gsdv-gui-rimg', '/tmp') do |tmp|
  tmp = File.realpath(tmp)
  workspace = File.join(tmp, 'imgws')
  home = File.join(tmp, 'home')
  bin = File.join(tmp, 'bin')
  store = File.join(tmp, 'store.json')
  record = File.join(tmp, 'agent.bytes')
  FileUtils.mkdir_p([workspace, home, bin], mode: 0o700)
  # The stub Agent reads its PTY raw, so Ctrl+V reaches it as the byte 0x16.
  %w[codex claude].each do |name|
    File.write(File.join(bin, name), "#!/bin/sh\nstty raw -echo\nexec cat > #{record}\n")
    File.chmod(0o755, File.join(bin, name))
  end
  File.write(store, JSON.generate(active: 0, rail_collapsed: false, theme_mode: 'light', language: 'english',
    runtime_settings: {remote_server_enabled: true, remote_server_host: '127.0.0.1', remote_server_port: @port},
    workspaces: [{path: workspace, agent_kind: 'codex'}]))
  env = {'PATH' => bin + File::PATH_SEPARATOR + ENV.fetch('PATH'), 'HOME' => home, 'TMPDIR' => tmp,
         'GSDV_STORE_PATH' => store, 'LANG' => 'en_US.UTF-8', 'TERM' => 'xterm-256color'}
  log = File.join(tmp, 'gui.log')
  gui = Process.spawn(env, binary, chdir: tmp, out: log, err: [:child, :out], unsetenv_others: true)
  begin
    listing = wait_for('remote workspace listing') do
      body = Net::HTTP.get(URI("http://127.0.0.1:#{@port}/api/workspace"), LOGIN) rescue nil
      body && JSON.parse(body)['workspaces']&.first
    end
    agent = listing.dig('rows', 0, 'cols', 0, 'agents', 0) || abort("no agent in #{listing}")
    target = {workspace_id: listing['workspace_id'], row_index: 0, col_index: 0, agent_id: agent['agent_id']}
    wait_for('agent PTY recorder') { File.exist?(record) }
    bad = post('/api/agent/image', target.merge(image_base64: 'bm90IGEgcG5n', mime_type: 'image/png'))
    abort "malformed image answered #{bad.code}: #{bad.body}" unless bad.code == '400'
    ok = post('/api/agent/image', target.merge(image_base64: Base64.strict_encode64(png), mime_type: 'image/png'))
    abort "image answered #{ok.code}: #{ok.body}" unless ok.code == '200'
    wait_for('paste key in the agent PTY') { File.binread(record).include?("\x16") }
    puts 'PASS remote image: 400 for a malformed PNG; a PNG is answered 200 and the Agent receives Ctrl+V'
  ensure
    Process.kill('TERM', gui) rescue nil
    Process.wait(gui) rescue nil
    IO.popen(['pbcopy'], 'w') { |io| io.write(saved_clipboard) }
    warn File.readlines(log).last(20).join if $! && File.file?(log)
  end
end
RUBY
