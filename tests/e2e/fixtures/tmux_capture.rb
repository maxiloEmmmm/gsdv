# Pane captures for tmux-driven E2E scripts that only return finished frames (Ruby twin of tmux_capture.sh).
# capture-pane reads the pane grid while the application's frame bytes are still arriving, so a raw
# capture can be half a frame (new rows on top, old rows below). Applications wrap each frame in
# synchronized output (DEC mode 2026); tmux shows that as #{synchronized_output_flag}. The flag and
# the capture come from one tmux command, so no output lands between them; a capture taken while the
# flag is 1 is dropped and taken again (tmux clears the flag itself after about a second when a frame
# stalls, so this never waits longer). See tests/e2e/third_party/tmux_sync_capture.sh.
# Example: require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require 'open3'

module TmuxCapture
  module_function

  # The pane's visible rows from a finished frame; extra arguments go to capture-pane. socket nil is the
  # default tmux server. Raises when tmux fails (server or pane gone).
  # Example: capture('gsdv-x', 'nmk:0.0') -> "rows…"; capture('gsdv-x', 'nmk:0.0', '-e') -> rows with SGR.
  def capture(socket, target, *flags)
    server = socket ? ['-L', socket] : []
    loop do
      out, err, status = Open3.capture3('tmux', *server, 'display-message', '-p', '-t', target,
                                        '#{synchronized_output_flag}', ';', 'capture-pane', '-p', *flags, '-t', target)
      raise "tmux capture-pane: #{err}" unless status.success?
      flag, text = out.split("\n", 2)
      return text.to_s unless flag == '1'
      sleep 0.01
    end
  end
end

# Script shorthand: the finished frame of a pane (default @pane) on the script's server @socket
# (nil: the default server).
# Example: @socket = 'gsdv-x'; @pane = 'nmk:0.0'; screen.include?('Repo'); screen('nmk:0.0', '-e').
def screen(target = @pane, *flags)
  TmuxCapture.capture(@socket, target, *flags)
end
