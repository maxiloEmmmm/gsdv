# Spec documents and restarts for an NmkV2Tui run (nmk_v2_tui.rb): commit gsdv-spec files on
# main, read them back from main, wait for ledger.json to reach a state (the store writer
# debounces), restart gsdv with an edited ledger (e.g. the NS focus a click sets), kill gsdv
# outright. Used by nmk_spec.sh and nmk_proposals.sh.
# Example: require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')
#          t.add_files('gsdv-spec/ps/p001.app/root.md' => "# app\n"); t.start; t.baseline
require File.expand_path('nmk_v2_tui.rb', __dir__)

class NmkV2Tui
  # Write workspace files (relative path -> text) and commit them on main.
  # Example: add_files('gsdv-spec/ps/p001.app/root.md' => "# app\n") -> one commit.
  def add_files(files)
    files.each do |path, text|
      full = File.join(@workspace, path)
      FileUtils.mkdir_p(File.dirname(full))
      File.write(full, text)
    end
    raise 'cannot commit the documents' unless git('add', '-A') && git('commit', '-qm', 'documents')
  end

  # Run git in the workspace; true when it succeeded. Example: git('commit', '-qam', 'x').
  def git(*args)
    system(git_env, 'git', '-C', @workspace, *args)
  end

  # The environment of the fixture's git: the run's HOME, no system config (the user's global
  # settings such as core.autocrlf stay out). Example: git_env -> {"HOME" => "/tmp/…/home", …}.
  def git_env
    {'HOME' => File.join(@run_dir, 'home'), 'GIT_CONFIG_NOSYSTEM' => '1'}
  end

  # Text of `path` on main, "" when missing. Example: on_main('gsdv-spec/r001.root.md').
  def on_main(path)
    IO.popen([git_env, 'git', '-C', @workspace, 'show', "main:#{path}"], err: File::NULL, &:read)
  end

  # The bin directory on gsdv's PATH, for wrappers, e.g. a slow `git`.
  def bin
    File.join(@run_dir, 'bin')
  end

  # Wait until ledger.json satisfies the block and return it, e.g.
  # saved('d1 asked') { |l| l.dig('questions', 'd1') }.
  def saved(what, seconds = 30)
    wait_for("ledger.json: #{what}", seconds) do
      value = (ledger rescue nil)
      value && yield(value) ? value : nil
    end
  end

  # Wait until NMK recorded the documents it routes changes against (the first load read from
  # the spec branches). Example: start; baseline.
  def baseline
    saved('the document baseline') { |l| l['doc_seen'].is_a?(Hash) && !l['doc_seen'].empty? }
  end

  # Stop gsdv, let the block edit the ledger, start again. Example: restart { |l|
  # l['ns']['main']['focus'] = 'd1' } -> d1 is the focus of NS Main.
  def restart
    stop
    if block_given?
      value = ledger
      yield value
      File.write(@ledger_path, JSON.pretty_generate(value))
    end
    start
  end

  # SIGKILL gsdv (none of its own cleanup runs), e.g. to end it mid-commit.
  def kill_gsdv
    system('pkill', '-KILL', '-f', "#{@binary} tui") || raise('gsdv was not running')
  end
end
