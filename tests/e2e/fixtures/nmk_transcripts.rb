# Record files of conversations as the real CLIs write them, for `gsdv nmk history` in an NmkV2Tui
# run (nmk_v2_tui.rb; the fake provider writes none): Codex rollouts, a K's beginning with a copy
# of its M's, and a Claude session with the files of its subagents. Beside what `history` shows
# they hold what it must not: reasoning, encrypted payloads, developer text, bookkeeping.
# Example: require File.expand_path('tests/e2e/fixtures/nmk_transcripts.rb')
#          t.codex_record('0199…', t.said('user', '改按钮')) -> <home>/.codex/sessions/…/rollout-….jsonl
require 'fileutils'
require 'json'

class NmkV2Tui
  # What `history` must never print. Example: check(HIDDEN.none? { |word| out.include?(word) }).
  HIDDEN = %w[HIDDEN-REASONING gAAAAAB HIDDEN-DEVELOPER HIDDEN-CONTEXT HIDDEN-COUNT HIDDEN-META].freeze

  # One Codex response item, e.g. item(type: 'reasoning') -> {"type":"response_item",…}.
  def item(payload)
    {timestamp: '2026-12-22T17:10:02.123Z', type: 'response_item', payload: payload}
  end

  # A Codex message, e.g. said('user', '改按钮').
  def said(role, text)
    item(type: 'message', role: role, content: [{type: 'input_text', text: text}])
  end

  # A Codex shell command with its wrapped output and exit code: two rows.
  # Example: ran('make t', "ok\n", 0) -> the call, then "Script completed …" + JSON.
  def ran(command, output, code)
    [item(type: 'custom_tool_call', name: 'exec', input: command),
     item(type: 'custom_tool_call_output',
          output: [{type: 'input_text', text: "Script completed\nWall time 0.4 seconds\nOutput:\n"},
                   {type: 'input_text', text: {chunk_id: 'a1', exit_code: code, output: output}.to_json}])]
  end

  # Rows of a Codex record that `history` leaves out.
  def codex_noise
    [item(type: 'reasoning', encrypted_content: 'gAAAAAB1', summary: 'HIDDEN-REASONING'),
     said('developer', 'HIDDEN-DEVELOPER'),
     said('user', "# AGENTS.md instructions for /w\nHIDDEN-CONTEXT"),
     said('user', "<environment_context>\nHIDDEN-CONTEXT\n</environment_context>"),
     {timestamp: 'x', type: 'event_msg', payload: {type: 'token_count', info: 'HIDDEN-COUNT'}},
     item(type: 'function_call', name: 'spawn_agent', arguments: {task_name: 'k13', message: 'gAAAAAB2'}.to_json)]
  end

  # Write the rollout of Codex thread `id`. Example: codex_record('0199…', [said('user', 'x')]).
  def codex_record(id, rows, meta = {})
    folder = File.join(@run_dir, 'home', '.codex', 'sessions', '2026', '12', '23')
    record(File.join(folder, "rollout-2026-12-23T01-10-00-#{id}.jsonl"),
           [{type: 'session_meta', payload: {id: id, note: 'HIDDEN-META'}.merge(meta)}, *rows])
  end

  # The rollout of a K: a copy of its M's rows, then its own. Example: codex_k_record('01a2…',
  # '0199…', m_rows, k_rows).
  def codex_k_record(id, m_id, copied, rows)
    own = {timestamp: 'x', type: 'event_msg', payload: {type: 'thread_settings_applied', thread_id: id}}
    task = item(type: 'agent_message', content: [{type: 'input_text', text: "Message Type: NEW_TASK\nPayload:\n"},
                                                 {type: 'encrypted_content', encrypted_content: 'gAAAAAB3'}])
    codex_record(id, [*copied, own, task, *rows], forked_from_id: m_id)
  end

  # Write Claude session `id` and its subagents (name -> rows). Example: claude_record('5d1c…',
  # rows, 'a1' => k_rows) -> <home>/.claude/projects/-w/5d1c….jsonl and 5d1c…/subagents/agent-a1.jsonl.
  def claude_record(id, rows, subagents)
    folder = File.join(@run_dir, 'home', '.claude', 'projects', '-w')
    record(File.join(folder, "#{id}.jsonl"), rows)
    subagents.each { |name, own| record(File.join(folder, id, 'subagents', "agent-#{name}.jsonl"), own) }
  end

  # One Claude row, e.g. claude_row('assistant', [{type: 'text', text: '好'}]).
  def claude_row(role, content, extra = {})
    {timestamp: '2026-12-22T17:10:02.123Z', type: role, message: {role: role, content: content}}.merge(extra)
  end

  # A Claude shell command and its output: two rows. Example: claude_ran('make t', 'ok').
  def claude_ran(command, output)
    [claude_row('assistant', [{type: 'thinking', thinking: 'HIDDEN-REASONING'},
                              {type: 'tool_use', name: 'Bash', input: {command: command, description: 'HIDDEN-META'}}]),
     claude_row('user', [{type: 'tool_result', content: output}])]
  end

  # Write JSONL rows to `path`, one per line.
  def record(path, rows)
    FileUtils.mkdir_p(File.dirname(path))
    File.write(path, rows.map { |row| "#{row.to_json}\n" }.join)
  end
end
