# A lease service of a workspace's own, for E2E: machines that do not exist, kept in one file, and
# faults on demand. The workspace's Makefile calls it for its `lease-*` targets.
#   <dir>/state.json   {"lab1": {"<holder>": {"claims": {…}, "info": {…}, "since": "…"}}}
#   <dir>/log.jsonl    each request with what came of it
#   <dir>/fault.json   {"down": true}              every request fails
#                      {"release": true}           only releases fail
#                      {"late": true}              an acquire takes and then fails
#                      {"odds": 0.2}               each request fails that often, an acquire half of
#                                                  these times after it took
#   <dir>/tags.json    {"lab1": ["x86"]}           what `list` says the machines are
# Example: MACHINE=lab1 HOLDER=ws/gsdv/t1 RESOURCES=svc-a:shared INFO='{}' ruby fake_leases.rb DIR acquire
require 'json'
require 'time'

module FakeLeases
  module_function

  # Whether two sets of claims cannot be held at once. Example: ({"*"=>"exclusive"}, {"a"=>"shared"}) -> true.
  def clash?(one, other)
    return true if one.key?('*') || other.key?('*')
    one.any? { |name, mode| other.key?(name) && [mode, other[name]].include?('exclusive') }
  end

  # RESOURCES as claims. Example: "svc-a:shared,svc-b" -> {"svc-a"=>"shared", "svc-b"=>"exclusive"}; "" -> the machine.
  def claims(text)
    return {'*' => 'exclusive'} if text.to_s.empty?
    text.split(',').to_h { |one| one.split(':').then { |name, mode| [name, mode || 'exclusive'] } }
  end

  # The state, e.g. {"lab1" => {}}; locked while the block runs, saved when it returns true.
  def state(dir)
    File.open(File.join(dir, 'lock'), 'w') do |lock|
      lock.flock(File::LOCK_EX)
      path = File.join(dir, 'state.json')
      now = JSON.parse(File.read(path))
      if yield now
        File.write(path + '.tmp', JSON.generate(now))
        File.rename(path + '.tmp', path)
      end
    end
  end

  # Serve one request of make and return the exit status.
  def serve(dir, what)
    fault = JSON.parse(File.read(File.join(dir, 'fault.json'))) rescue {}
    unlucky = rand < fault['odds'].to_f
    late = what == 'acquire' && (fault['late'] || (unlucky && rand < 0.5))
    fails = fault['down'] || (what == 'release' && fault['release']) || (unlucky && !late)
    machine, holder = ENV.values_at('MACHINE', 'HOLDER')
    row = {at: Time.now.iso8601(3), what: what, machine: machine, holder: holder}
    said, ok = nil
    state(dir) do |now|
      if fails
        said = 'the lease service does not answer'
      elsif what == 'list'
        tags = JSON.parse(File.read(File.join(dir, 'tags.json'))) rescue {}
        rows = now.map do |name, holders|
          {machine: name, address: name, tags: tags[name].to_a, leases: holders.map { |who, one| {info: one['info'].merge('holder' => who), claims: one['claims'], since: one['since']} }}
        end
        puts JSON.generate(machines: rows)
        ok = true
        next false
      elsif !now.key?(machine)
        said = "no machine #{machine}"
      elsif what == 'release'
        ok = true
        now[machine].delete(holder)
      else
        wanted = claims(ENV['RESOURCES'])
        other = now[machine].find { |who, one| who != holder && clash?(one['claims'], wanted) }
        if other
          said = "#{other[0]} has #{other[1]['claims'].keys.join(',')}"
        else
          now[machine][holder] = {claims: wanted, info: JSON.parse(ENV['INFO'] || '{}'), since: Time.now.iso8601}
          ok = !late
          said = 'timed out' if late
          next true
        end
      end
      ok && !fails
    end
    File.open(File.join(dir, 'log.jsonl'), 'a') { |file| file.puts row.merge(ok: !!ok, said: said).to_json } unless what == 'list'
    warn said unless ok
    ok ? 0 : 2
  end
end

exit FakeLeases.serve(ARGV[0], ARGV[1]) if $PROGRAM_NAME == __FILE__
