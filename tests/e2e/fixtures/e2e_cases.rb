# E2E case filter shared by the multi-case Ruby scripts (tests/e2e/INDEX.md lists every case).
#   E2E_ONLY=<case>[,<case>…]  runs only those cases (in script order);
#   E2E_ONLY=list              prints each case with its one-line description and exits 0;
#   unset                      runs every case.
# An unknown name stops the script before it runs anything. A script's older variable (e.g.
# NMK_MR_ONLY) keeps working as an alias when E2E_ONLY is unset; `legacy_map` translates its
# old values (one value may stand for several cases).
# Example:
#   require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')
#   E2eCases.declare({'branch-from' => 'nmk branch --from creates the target branch'},
#                    legacy: 'NMK_MR_ONLY', legacy_map: {'branch' => ['branch-from']})
#   if E2eCases.run?('branch-from') … end
module E2eCases
  module_function

  # Declare the script's cases (name => description, in run order) and read the selection;
  # call it before any setup so `list` and a typo cost nothing.
  # Example: declare({'a' => 'first', 'b' => 'second'}) with E2E_ONLY=b -> run?('a') false.
  def declare(cases, legacy: nil, legacy_map: {})
    @cases = cases
    raw = ENV['E2E_ONLY'].to_s.strip
    if raw.empty? && legacy && !ENV[legacy].to_s.strip.empty?
      raw = ENV[legacy].split(',').flat_map { |value| Array(legacy_map.fetch(value.strip, value.strip)) }.join(',')
    end
    if raw == 'list'
      width = cases.keys.map(&:size).max
      cases.each { |name, text| puts "#{name.ljust(width)}  #{text}" }
      exit 0
    end
    @only = raw.empty? ? nil : raw.split(',').map(&:strip).reject(&:empty?)
    unknown = (@only || []) - cases.keys
    abort "E2E_ONLY: unknown case(s) #{unknown.join(', ')}; E2E_ONLY=list shows the cases" unless unknown.empty?
  end

  # Whether the named (declared) case runs in this invocation.
  # Example: run?('branch-from') -> true when E2E_ONLY is unset or names it.
  def run?(name)
    raise ArgumentError, "undeclared E2E case #{name}" unless @cases&.key?(name)
    @only.nil? || @only.include?(name)
  end

  # Whether any of the named cases runs (for setup several cases share).
  # Example: any?('restart', 'batch') -> true when E2E_ONLY=batch.
  def any?(*names)
    names.any? { |name| run?(name) }
  end
end
