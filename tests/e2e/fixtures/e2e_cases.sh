# E2E case filter shared by the multi-case shell scripts (POSIX sh; tests/e2e/INDEX.md lists
# every case).
#   E2E_ONLY=<case>[,<case>…]  runs only those cases (in script order);
#   E2E_ONLY=list              prints each case with its one-line description and exits 0;
#   unset                      runs every case.
# An unknown name stops the script before it runs anything.
# Example:
#   . "$(dirname "$0")/../fixtures/e2e_cases.sh"
#   e2e_cases escape-dialog 'Escape closing a dialog never reaches the Agent' \
#             mouse-sgr 'wheel and clicks reach the Agent as SGR reports'
#   if e2e_case escape-dialog; then …; fi

# Declare the cases as name / description pairs (in run order) and read E2E_ONLY; call it before
# any setup so `list` and a typo cost nothing.
# Example: e2e_cases a 'first' b 'second' with E2E_ONLY=b -> e2e_case a fails, e2e_case b succeeds.
e2e_cases() {
  E2E_CASE_NAMES=,
  _e2e_listing=
  while [ "$#" -ge 2 ]; do
    E2E_CASE_NAMES="$E2E_CASE_NAMES$1,"
    _e2e_listing="$_e2e_listing$(printf '%-24s %s' "$1" "$2")
"
    shift 2
  done
  E2E_SELECTED=$(printf '%s' "${E2E_ONLY:-}" | tr -d ' ')
  if [ "$E2E_SELECTED" = list ]; then
    printf '%s' "$_e2e_listing"
    exit 0
  fi
  _e2e_rest=$E2E_SELECTED,
  while [ -n "$_e2e_rest" ]; do
    _e2e_name=${_e2e_rest%%,*}
    _e2e_rest=${_e2e_rest#*,}
    case "$E2E_CASE_NAMES" in
      *",$_e2e_name,"*) ;;
      *)
        [ -z "$_e2e_name" ] && continue
        printf 'E2E_ONLY: unknown case %s; E2E_ONLY=list shows the cases\n' "$_e2e_name" >&2
        exit 2
        ;;
    esac
  done
}

# Succeeds when the named case runs in this invocation.
# Example: e2e_case mouse-sgr -> status 0 when E2E_ONLY is unset or names mouse-sgr.
e2e_case() {
  case "$E2E_CASE_NAMES" in
    *",$1,"*) ;;
    *)
      printf 'e2e_case: undeclared case %s\n' "$1" >&2
      exit 2
      ;;
  esac
  [ -z "$E2E_SELECTED" ] && return 0
  case ",$E2E_SELECTED," in
    *",$1,"*) return 0 ;;
  esac
  return 1
}
