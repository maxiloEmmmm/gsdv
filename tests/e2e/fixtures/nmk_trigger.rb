# Trigger files for the stub provider (nmk_provider.rb). The stub polls `<prefix>.run`, `.busy`,
# `.busy-run`, `.fail-turn`, `.storm` … every 0.1 s and reads a trigger as soon as it exists; a
# file it sees between File.write's create and its write reads empty or cut (`JSON.parse` raises),
# which ends the stub's trigger loop for good and every later trigger of that agent is ignored.
# So a trigger appears only whole: written under a hidden staging name, then renamed into place.
# Example: require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')

# Publish trigger `path` with `text` in one rename (the staging name matches none of the stub's
# globs). Example: publish_trigger(prefix('m1') + '.run', ['show'].to_json) -> m1 runs `show`.
def publish_trigger(path, text)
  staged = File.join(File.dirname(path), ".staged-#{File.basename(path)}")
  File.write(staged, text)
  File.rename(staged, path)
end

# Make the stub agent at `prefix` take one work turn that runs no command (a short `.busy`), as a
# real agent works a turn after a digest (the stub takes no turn for a digest alone), and wait
# until the turn reached its end (Ready follows 0.4 s later). Example: take_turn(prefix('k4')) ->
# k4 worked a turn and goes idle.
def take_turn(prefix, seconds = 40)
  done = prefix + '.busy-done'
  File.delete(done) if File.exist?(done)
  publish_trigger(prefix + '.busy', '0.4')
  deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + seconds
  until File.exist?(done)
    abort "FAIL the turn of #{File.basename(prefix)[0, 12]} did not run" if Process.clock_gettime(Process::CLOCK_MONOTONIC) > deadline
    sleep 0.05
  end
end
