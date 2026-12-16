# `--for-user` for E2E agents: every command that may become a draft for the user's `done`
# carries the N's one line for the user (n.md, 「给用户的一句话」), as a real N does. Scripts pass
# their `gsdv nmk` arguments through `NmkForUser.args`; arguments that already name
# `--for-user` (or `--no-for-user`, removed, to test the refusal) are left as given.
# Example: require File.expand_path('tests/e2e/fixtures/nmk_for_user.rb')
module NmkForUser
  module_function

  # Commands that draft (always, or while the user has not typed to the N).
  DRAFTING = %w[answer accept return amend spec request notify handoff withdraw start-steps submit discard depend cancel].freeze

  # The default line: the command and its first argument, short and on one line.
  # Example: text(['answer', 'd6', '…']) -> "E2E answer d6".
  def text(args)
    "E2E #{args.first(2).join(' ').gsub(/\s+/, ' ')[0, 60]}"
  end

  # The arguments with `--for-user` added when the command may draft.
  # Example: args(['answer', 'd6', 'x']) -> ['answer', 'd6', 'x', '--for-user', 'E2E answer d6'];
  # args(['answer', 'd6', 'x', '--no-for-user']) -> ['answer', 'd6', 'x'].
  def args(args)
    args = args.map(&:to_s)
    return args - ['--no-for-user'] if args.include?('--no-for-user')
    return args if args.include?('--for-user') || !DRAFTING.include?(args.first)
    [*args, '--for-user', text(args)]
  end
end
