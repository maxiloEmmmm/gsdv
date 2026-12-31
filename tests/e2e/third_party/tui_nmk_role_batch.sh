#!/bin/sh
# 「批量提交」 of the global role settings in the TUI: its form has a second submit button that saves
# the global set and gives it to every NS of the workspace, whatever they set for themselves.
#   1. the form of an NS has no such button; the plain submit of the global one leaves what the NS
#      set for themselves;
#   2. the second button names the running agents of every NS that restart; cancelled, nothing is
#      saved; confirmed, both M restart with the global model, their NS keep no M setting of their
#      own, and the setting of the other role stays.
# Example: tests/e2e/third_party/tui_nmk_role_batch.sh [path/to/gsdv]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')

LEDGER = {
  ns: {main: {label: 'Main'}, beta: {label: 'Beta'}},
  agents: {'c-beta' => {ns: 'beta', role: 'main', label: 'Beta'},
           'm1' => {ns: 'main', role: 'm', label: 'alpha'}, 'm2' => {ns: 'beta', role: 'm', label: 'omega'}},
  serials: {m: 2}
}
OWN = {'main' => {'m' => {'codex' => {'model' => 'own-main'}}, 'talk' => {'codex' => {'model' => 'own-talk'}}},
       'beta' => {'m' => {'codex' => {'model' => 'own-beta', 'effort' => 'medium'}}}}.freeze

NmkV2Tui.run('tui-nmk-role-batch', LEDGER) do |t|
  path = File.join(t.run_dir, 'store.json')
  read = -> { JSON.parse(File.read(path)) }
  File.write(path, JSON.generate(read.call.tap { |all| all['workspaces'][0]['nmk_settings'].merge!('ns' => OWN, 'mode' => 'nmk') }))
  # What the NS set for themselves; gsdv writes what is not set as {}.
  filled = ->(all) { all.is_a?(Hash) ? all.transform_values(&filled).reject { |_, value| value == {} } : all }
  own = -> { filled.call(read.call.dig('workspaces', 0, 'nmk_settings', 'ns') || {}) }
  global = -> { read.call.dig('nmk_defaults', 'm', 'codex', 'model') }
  model = ->(id) { t.argv(id).each_cons(2).find { |flag, _| flag == '--model' }&.last }
  # Open the form of M in the settings tile `place`, e.g. 'Global defaults'. Tiles stand apart, the
  # same words elsewhere do not.
  form = lambda do |place|
    t.nmk_menu('Role settings')
    t.click_text(/(?<=   )#{place}(?=   )/, offset: 1)
    t.click_text(place == 'Global defaults' ? /(?<=    )M(?=    )/ : /M: codex ·/)
    t.find_text('empty inherits')
  end

  t.start
  %w[m1 m2].each { |id| t.open(id) }
  t.keys('F7')
  t.wait_for('both M run with the model of their NS', 60) do
    %w[m1 m2].all? { |id| t.pids(id).size == 1 } && model.call('m1') == 'own-main' && model.call('m2') == 'own-beta'
  end

  form.call('Beta')
  t.check(!t.screen.include?('[Submit to all NS]'), 'an NS has no batch submit', t.screen)
  t.keys('Escape')
  form.call('Global defaults')
  t.check(t.screen.include?('[Submit to all NS]'), 'the global form has it', t.screen)
  t.keys('Tab', 'gpt-one')
  t.click_text('[Submit]', offset: 1)
  t.wait_for('the plain submit saves the global model') { global.call == 'gpt-one' }
  t.check(own.call == OWN, 'the plain submit leaves the NS as they are', own.call)
  puts 'ok submit: the global set is saved, the NS keep their own'

  2.times do |round|
    form.call('Global defaults')
    t.keys('Tab', '-all')
    t.click_text('[Submit to all NS]', offset: 1)
    t.wait_for('the question names both M') { t.screen.gsub(/[\s│]+/, '').include?('Saveandrestartm1,m2now?') }
    t.keys(round.zero? ? 'Escape' : 'Enter')
    next unless round.zero?

    sleep 1
    t.check(own.call == OWN && global.call == 'gpt-one', 'cancel saves nothing', read.call)
  end
  t.wait_for('both M run with the global model', 60) do
    %w[m1 m2].all? { |id| t.pids(id).size == 2 && model.call(id) == 'gpt-one-all' }
  end
  t.check(global.call == 'gpt-one-all' && own.call == {'main' => OWN['main'].slice('talk')},
          'no NS has an M setting of its own; the other role stays', read.call)
  puts 'ok batch submit: every NS follows the global M, the other role is untouched'
end
RUBY
