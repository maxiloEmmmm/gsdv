# Pane captures for tmux-driven E2E scripts that only return finished frames (sourced; POSIX sh).
# capture-pane reads the pane grid while the application's frame bytes are still arriving, so a raw
# capture can be half a frame (new rows on top, old rows below). Applications wrap each frame in
# synchronized output (DEC mode 2026); tmux shows that as #{synchronized_output_flag}. The flag and
# the capture come from one tmux command, so no output lands between them; a capture taken while the
# flag is 1 is dropped and taken again (tmux clears the flag itself after about a second when a frame
# stalls, so this never waits longer). See tests/e2e/third_party/tmux_sync_capture.sh.

# Print the pane's visible rows from a finished frame; extra arguments go to capture-pane.
# Fails like capture-pane when the server or pane is gone.
# Example: tmux_capture "$socket" "$pane" -> the rows; tmux_capture "$socket" "$pane" -e -> with SGR.
tmux_capture() {
  _tc_socket=$1 _tc_target=$2
  shift 2
  while :; do
    # The trailing x keeps the capture's own trailing newlines.
    _tc_out=$(tmux -L "$_tc_socket" display-message -p -t "$_tc_target" '#{synchronized_output_flag}' \; \
      capture-pane -p "$@" -t "$_tc_target" && echo x) || return 1
    _tc_out=${_tc_out%x}
    case $_tc_out in
      1*) sleep 0.01 ;;
      *)
        printf '%s' "${_tc_out#*
}"
        return 0
        ;;
    esac
  done
}
