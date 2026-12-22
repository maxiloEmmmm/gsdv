#!/bin/sh
# Commands gsdv runs for the user cannot take the terminal gsdv runs in (own_session.rs). Terminal
# mechanism (POSIX job control): an interactive shell makes itself the foreground process group of
# its controlling terminal; a process of another group that then reads the terminal gets SIGTTIN,
# which stops it. gsdv's `--cmd` run of `zsh -ic …` did that to gsdv: state T, screen frozen, every
# agent without its reader, until SIGCONT.
# gsdv runs under an interactive zsh in a private tmux; a delivery's `--cmd` is an interactive zsh,
# keys are typed meanwhile. Checks: gsdv is never stopped, stays the terminal's foreground group,
# takes the keys, and the change lands.
# Example: sh tests/e2e/third_party/tui_own_terminal.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
command -v zsh >/dev/null || { echo 'SKIP: no zsh'; exit 0; }
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_scene.rb')

scene = NmkScene.new('ownterm', ms: %w[m1], steps: {'sa0001' => 'Alpha'})
# The TUI as a job of an interactive shell, like a user starts it.
scene.define_singleton_method(:start) do
  system(@env, 'tmux', '-L', @socket, '-f', '/dev/null', 'new-session', '-d', '-s', @name, '-x', '160', '-y', '45',
         '-c', @workspace, 'zsh', '-f', '-i') || raise('cannot start zsh')
  wait_for('the prompt') { screen.strip.end_with?('%') }
  keys("#{@binary} tui --fps 30", 'Enter')
  wait_for('the NMK NS list') { screen.include?('Overview') && screen.include?('+ NS') }
end
begin
  scene.start
  scene.open('m1')
  change = scene.json('m1', ['start', scene.node('sa0001')])['change']
  scene.json('m1', ['declare', 'k1', change])
  scene.commit(File.join(scene.nmk_dir, 'worktrees', change), 'src/alpha.txt', "alpha\n")
  gsdv = IO.popen(['pgrep', '-f', "^#{scene.binary} tui"], &:read).split.first or raise 'gsdv is not running'
  scene.json('m1', ['result', 'done', '--case', scene.case_of('sa0001'), '--cmd', "zsh -fic 'sleep 2; true'",
                    '--change', change], as: 'k1')
  # gsdv reads every key: the one that reached it as a background group stopped it.
  states = 16.times.map do
    scene.keys('C-l')
    sleep 0.25
    IO.popen(['ps', '-o', 'stat=,pgid=,tpgid=', '-p', gsdv], &:read).split
  end
  stopped = states.reject { |stat, pgid, tpgid| stat && !stat.start_with?('T') && pgid == tpgid }
  scene.check(stopped.empty?, 'gsdv lost its terminal (stat, pgid, tpgid)', stopped.uniq)
  scene.wait_for('the change landed', 60) { scene.ledger.dig('changes', change, 'landed_at') }
  scene.keys('F7')
  scene.wait_for('F7 closes the agent') { !scene.screen.include?('[F7 Close]') }
  puts 'PASS: an interactive shell in --cmd left the terminal to gsdv; keys worked and the change landed'
ensure
  scene.cleanup
end
RUBY
