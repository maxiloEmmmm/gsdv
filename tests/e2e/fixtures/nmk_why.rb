# `--why` for E2E agents: every spec write of an N carries its one line for the document change
# feed (n.md, 「每次写文档都带 --why」), as a real N does. Scripts pass their `gsdv nmk` arguments
# through `NmkWhy.args`; arguments that already name `--why` (or `--no-why`, to test the
# refusal) are left as given.
# Example: require File.expand_path('tests/e2e/fixtures/nmk_why.rb')
module NmkWhy
  module_function

  # The default line: the spec command and its target, short and on one line.
  # Example: text(['spec', 'edit', 'aaaaaa', …]) -> "E2E spec edit aaaaaa".
  def text(args)
    "E2E #{args.first(3).join(' ').gsub(/\s+/, ' ')[0, 60]}"
  end

  # The arguments with `--why` added to a spec write.
  # Example: args(['spec', 'edit', 'n', '--old-file', 'o', '--new-file', 'n2']) -> […,
  # '--why', 'E2E spec edit n']; args(['answer', 'd6', 'x']) -> unchanged;
  # args(['spec', 'edit', 'n', '--no-why']) -> ['spec', 'edit', 'n'].
  def args(args)
    args = args.map(&:to_s)
    return args - ['--no-why'] if args.include?('--no-why')
    return args if args.first != 'spec' || args.include?('--why')
    [*args, '--why', text(args)]
  end
end
