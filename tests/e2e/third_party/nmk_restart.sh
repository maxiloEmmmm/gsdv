#!/bin/sh
# NMK v2 restart and unanswered questions (docs/nmk-v2.md §10.7) through the real TUI, socket and
# ledger with the fake provider v2: an M and its K each ask the user; after gsdv restarts, the
# M's `inbox` still lists both (its own and its K's) and the K's `--as k1 inbox` lists its own;
# a withdrawn question leaves both lists.
# Example: sh tests/e2e/third_party/nmk_restart.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_scene.rb')

scene = NmkScene.new('restart', ms: %w[m1], steps: {'sa0001' => 'Alpha'})
check = scene.method(:check)
# The question IDs an inbox reply lists. Example: ids.(reply) -> ["d1", "d2"].
ids = ->(reply) { reply['questions'].map { |question| question['id'] } }
begin
  scene.start
  scene.open('m1')
  scene.json('m1', ['start', scene.node('sa0001')])
  scene.json('m1', %w[declare k1 c1])
  m_question = scene.json('m1', ['ask', 'M 想确认：要不要拆两步？', '--option', '拆', '--option', '不拆', '--recommend', '拆'])['question']
  k_question = scene.json('m1', ['ask', 'K 想确认：接口用 v2 吗？'], as: 'k1')['question']
  check.(ids.(scene.json('m1', ['inbox'])) == [m_question, k_question], 'M lists its and its K\'s questions')
  check.(ids.(scene.json('m1', ['inbox'], as: 'k1')) == [k_question], 'K lists its own')
  thread = JSON.parse(File.readlines(scene.peer('m1', '.sessions')).last).fetch('thread')
  puts 'ok before the restart: both questions listed'

  scene.stop
  scene.start
  scene.open('m1')
  session = JSON.parse(File.readlines(scene.peer('m1', '.sessions')).last)
  check.(session['resumed'] && session['thread'] == thread, 'm1 resumed its session', session)
  m_inbox = scene.run('m1', ['inbox'])
  check.(m_inbox['status'].zero? && m_inbox['out'].include?("还没答复的问题") &&
         m_inbox['out'].include?("#{m_question}（m1）M 想确认") && m_inbox['out'].include?("#{k_question}（m1:k1 · c1）K 想确认"),
         'M inbox after the restart lists both questions', m_inbox)
  k_inbox = scene.run('m1', {argv: ['inbox'], as: 'k1'})
  check.(k_inbox['status'].zero? && k_inbox['out'].include?("#{k_question}（m1:k1 · c1）") && !k_inbox['out'].include?(m_question),
         'K inbox after the restart lists its own question only', k_inbox)
  puts 'ok after the restart: M and K inboxes list their unanswered questions'

  row = scene.run('m1', {argv: ['withdraw', m_question, 'x'], as: 'k1'})
  check.(row['status'] == 1 && row['err'].include?('did not ask'), 'a K cannot withdraw the M\'s question', row)
  scene.json('m1', ['withdraw', k_question, '自己查到了'], as: 'k1')
  check.(ids.(scene.json('m1', ['inbox'])) == [m_question], 'the withdrawn question left M\'s list')
  check.(ids.(scene.json('m1', ['inbox'], as: 'k1')).empty?, 'and K\'s')
  puts 'ok withdraw: only the asker withdraws; withdrawn questions leave the lists'
  puts 'PASS nmk_restart'
rescue
  puts(scene.screen) rescue nil
  raise
ensure
  scene.cleanup
end
RUBY
