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
