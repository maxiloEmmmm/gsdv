# rtex: the e-TeX port (etex.ch)

rtex ports e-TeX 2.6 (`etex.ch`, 335 change blocks applied to tex.web
3.141592653) and the five pdfTeX primitives that LaTeX needs
(`\expanded`, `\pdfstrcmp`, `\pdffilesize`, `\pdfelapsedtime`,
`\pdfshellescape`; README "LaTeX"). Specification: `etex.ch` only (and
`pdftex.web` for the pdfTeX part); the official e-TRIP test validates it.

## Section numbers

All section numbers in rtex are **etex.web** numbers, i.e. the sections
of tex.web with etex.ch applied (as TIE would merge them). etex.ch inserts
no section before tex.web §1379, so:

- §1–§1378 are exactly tex.web's sections. A change made by etex.ch to
  such a section is cited as `§N (etex.ch)` (or marked `// etex.ch` at
  the changed line);
- §1379–§1601 are e-TeX's new chapter `[53a] The extended features of
  e-TeX` (tex.web's `[54] System-dependent changes` becomes §1602, the
  index §1603);
- the pdfTeX part cites `pdftex.web §N` explicitly (pdfTeX 1.40 numbering).

To look a number up, merge the files the way TIE does (apply each
`@x…@y…@z` block to the first matching tex.web lines after the previous
one) and count sections (`@ `, `@*`); a block never splits a section.

## Compatibility and extended mode

As etex.ch prescribes (§1379), rtex starts in **compatibility mode**
(`eTeX_mode=0`): no new primitives, Knuth's TeX behaviour, and the trip
test passes unchanged. INITEX enters **extended mode** when the first
line starts with `*` (`rtex '*\input file'`): §1379 generates all e-TeX
primitives, prints `entering extended mode`, and allows registers up to
32767. A format remembers the mode (§1385/§1386). rtex also generates
its pdfTeX primitives in extended mode only, so compatibility mode
keeps tex.web's hash table.

## Modules

e-TeX's chapter [53a] is split by theme; each module holds the constants,
macros and procedures declared in its sections. Fragments that a tex.web
procedure expands (`Cases for …`, `Handle … and return`, …) stay with that
procedure in its chapter module, as everywhere in rtex.

| Module | etex.web sections | Contents |
|---|---|---|
| `etex_mode` | §1379–§1391, §1394–§1405 | `eTeX_ex`, `eTeX_state`, `eTeX_enabled`, `Generate all e-TeX primitives`, item codes of `\currentgrouplevel` … `\parshapedimen` |
| `etex_trace` | §1392–§1393, §1406–§1412, §1420–§1422, §1508–§1512 | `print_group`, `group_trace`, `show_save_groups`, `print_if_line`, `group_warning`, `if_warning`, `file_warning` |
| `etex_tokens` | §1413–§1419 | `scan_general_text`, `\showtokens`, `\unexpanded`, `\detokenize` |
| `etex_texxet` | §1428–§1481 | `\middle`, glue rounding, TeX--XeT: LR stack, `new_edge`, `reverse`, `just_copy`, `just_reverse`, `app_display` |
| `etex_pseudo` | §1482–§1496 | `\scantokens` (`pseudo_start`, `pseudo_input`, `pseudo_close`), `\readline` |
| `etex_cond` | §1497–§1507 | `\unless`, `\ifdefined`, `\ifcsname`, `\iffontchar`, `\protected`, `get_x_or_protected` |
| `etex_expr` | §1513–§1543 | `scan_expr`, `scan_normal_glue`, `scan_mu_glue`, `add_or_sub`, `quotient`, `fract`, glue item codes |
| `etex_sparse` | §1544–§1576 | registers 256…32767 and mark classes: `find_sa_element`, `new_index`, `delete_sa_ref`, `print_sa_num`, `show_sa`, `do_marks`, `sa_save`, `sa_destroy`, `sa_def`, `sa_w_def`, `gsa_def`, `gsa_w_def`, `sa_restore`; `fetch_box`, `change_box`, `sa_define`, `sa_word_define` |
| `etex_para` | §1577–§1601 | `\lastlinefit`, `\savinghyphcodes` (`set_hyph_index`, `set_lc_code`), `\savingvdiscards` (`page_disc`, `split_disc`), penalties arrays |
| `pdftex` | pdftex.web §442, §443, §450, §494–§498, §673, §680, §686, §687, §708, §1537, §1555, §1584 | `\expanded`, `\pdfstrcmp` (`scan_pdf_ext_toks`, `compare_strings`); `\pdffilesize`, `\pdfelapsedtime`, `\pdfshellescape` (LaTeX phase) |

All e-TeX globals are fields of `Globals` (globals.rs, §982,
§1383–§1594).

## Implementation notes

- Compatibility mode keeps Knuth's results: where etex.ch replaces
  tex.web code that compatibility mode runs (e.g. §1145–§1147 in
  `init_math`), etex.ch's version gives the same results there, and the
  trip test passes.
- §141 makes `mark_ptr` a `link` field (`mark_class=info(p+1)`) and §142
  keeps `adjust_ptr` as `.int`; §1101 `make_mark` sets `mark_class`.
  §1071 moves `ship_out_flag` / `leader_flag` and adds `global_box_flag`
  (§1075, §1077, §1241 and `show_save_groups` follow it).
- §1454 is the compiled `reverse`; the "NEW VERSION" §1455–§1458 is
  inside a WEB meta-comment `@{…@}` and is not ported.
- `LR_save`, `LR_box` and `delim_ptr` are parameterless macros for
  `eTeX_aux` and so are expanded in place
  (`self.cur_list.etex_aux_field` with the macro name in a comment), like
  `tail` and `loc`.
- etex.ch's `expand_depth_count`/`expand_depth` check in `scan_expr` is
  left out: both are web2c tex.ch variables that tex.web and etex.ch
  never declare.

## Tests

`tests/e2e/third_party/rtex_etrip.sh` runs the e-TRIP test (etripman.tex,
TeX Live's etrip masters); the allowed differences are listed in the
README ("e-TRIP test").

`tests/cases/etex_*.tex` run in extended mode (`compare.rs` passes the
first line `*NAME`); `rtex_tectonic.sh` does the same and compares them
with Tectonic (XeTeX, always extended). `etex_expand` and `etex_show`
agree with Tectonic line for line, and so does `etex_numexpr` (expected
files from Tectonic).

## Change blocks

`etex.ch line` is the line of the `@x`; `§` the tex.web section changed;
status `doc only` means commentary, `placement only` the position of a
Pascal declaration group (no Rust code).

| etex.ch line | § | rtex module | procedure | etex.ch tag | status |
|---|---|---|---|---|---|
| 21 | — | `constants` |  | this is e-TeX | doc only |
| 55 | — | `constants` |  | history | doc only |
| 120 | — | `constants` |  | logo, TeXXeT | doc only |
| 150 | — | `constants` |  | bug fix (print only changed modules) | doc only |
| 157 | — | `constants` |  | basic | doc only |
| 168 | §1 | `constants` |  | this is e-TeX | doc only |
| 175 | §2 | `constants` |  | basic | doc only |
| 182 | §2 | `constants` |  | basic | doc only |
| 192 | §2 | `constants` |  | basic | done |
| 213 | §3 | `constants` |  | basic | doc only |
| 220 | §15 | `constants` |  | basic | done |
| 230 | §135 | `nodes` |  | TeXXeT | doc only |
| 237 | §141 | `nodes` |  | marks | doc only |
| 245 | §141 | `nodes` |  | marks | done |
| 252 | §142 | `nodes` |  | marks | done |
| 259 | §147 | `nodes` |  | TeXXeT | doc only |
| 270 | §147 | `nodes` |  | TeXXeT | done |
| 290 | §175 | `display` |  | TeXXeT | done |
| 297 | §184 | `display` |  | TeXXeT | done |
| 306 | §192 | `display` |  | TeXXeT | done |
| 319 | §196 | `display` |  | marks | done |
| 329 | §208 | `commands` |  | saved_items | doc only |
| 336 | §208 | `commands` |  | TeXXeT | doc only |
| 343 | §208 | `commands` |  | middle | doc only |
| 350 | §209 | `commands` |  | basic | doc only |
| 357 | §209 | `commands` |  | penalties | doc only |
| 364 | §209 | `commands` |  | protected | doc only |
| 371 | §209 | `commands` |  | read_line | doc only |
| 378 | §210 | `commands` |  | scan_tokens | doc only |
| 385 | §210 | `commands` |  | unexpanded | doc only |
| 392 | §212 | `nest` |  | basic | done |
| 405 | §212 | `nest` |  | basic | done |
| 412 | §213 | `nest` |  | basic | done |
| 422 | §215 | `nest` |  | basic | done |
| 429 | §216 | `nest` | `push_nest` | basic | done |
| 436 | §230 | `eqtb` |  | basic, every_eof | done |
| 448 | §230 | `eqtb` |  | basic, penalties | done |
| 462 | §231 | `eqtb` |  | basic | done |
| 469 | §232 | `eqtb` |  | penalties | done |
| 477 | §233 | `eqtb` |  | penalties | done |
| 492 | §236 | `eqtb` |  | basic | done |
| 513 | §236 | `eqtb` |  | basic | done |
| 529 | §237 | `eqtb` | `print_param` | basic | done |
| 536 | §264 | `hash` | `primitive` | basic | done |
| 542 | §264 | `hash` | `primitive` | basic | done |
| 555 | §265 | `hash` |  | penalties | done |
| 561 | §265 | `hash` |  | sparse arrays | done |
| 567 | §266 | `hash` |  | cond | done |
| 574 | §266 | `hash` |  | marks | done |
| 582 | §266 | `hash` |  | read_line | done |
| 589 | §266 | `hash` |  | penalties | done |
| 598 | §266 | `hash` |  | unexpanded | done |
| 605 | §266 | `hash` |  | sparse arrays | done |
| 611 | §266 | `hash` |  | TeXXeT | done |
| 618 | §268 | `save` |  | sparse arrays | doc only |
| 624 | §268 | `save` |  | tracing | doc only |
| 637 | §268 | `save` |  | basic | done |
| 646 | §273 | `save` |  | tracing | doc only |
| 652 | §273 | `save` | `check_full_save_stack` | tracing | done |
| 658 | §274 | `save` | `new_save_level` | tracing | done |
| 667 | §274 | `save` | `new_save_level` | tracing | done |
| 675 | §275 | `save` | `eq_destroy` | sparse arrays | done |
| 682 | §277 | `save` |  | tracing | done |
| 691 | §277 | `save` | `eq_define` | tracing | done |
| 703 | §277 | `save` | `eq_define` | tracing | doc only |
| 710 | §278 | `save` | `eq_word_define` | tracing | done |
| 722 | §278 | `save` | `eq_word_define` | tracing | doc only |
| 729 | §279 | `save` | `geq_define` | tracing | done |
| 740 | §279 | `save` | `geq_word_define` | tracing | done |
| 749 | §281 | `save` |  | tracing | placement only |
| 755 | §281 | `save` | `unsave` | optimized \aftergroup | done |
| 763 | §282 | `save` |  | sparse arrays | done |
| 772 | §282 | `save` |  | tracing | done |
| 782 | §284 | `save` |  | tracing | placement only |
| 788 | §289 | `tokens` |  | protected | done |
| 795 | §294 | `tokens` |  | protected | done |
| 801 | §296 | `tokens` | `print_meaning` | marks | done |
| 807 | §298 | `syntax` | `print_cmd_chr` | protected | done |
| 814 | §299 | `syntax` | `show_cur_cmd_chr` | tracing | done |
| 823 | §299 | `syntax` | `show_cur_cmd_chr` | tracing | done |
| 845 | §303 | `input_stack` | `show_context` | scan_tokens | doc only |
| 853 | §307 | `input_stack` |  | basic, every_eof | doc only |
| 864 | §307 | `input_stack` |  | basic | done |
| 875 | §311 | `input_stack` | `show_context` | scan_tokens | done |
| 881 | §313 | `input_stack` |  | scan_tokens | done |
| 889 | §314 | `input_stack` |  | basic | done |
| 896 | §326 | `input_maint` |  | optimized \aftergroup | done |
| 911 | §328 | `input_maint` | `begin_file_reading` | every_eof, tracing_nesting | done |
| 919 | §329 | `input_maint` | `end_file_reading` | scan_tokens | done |
| 926 | §331 | `input_maint` |  | tracing_nesting | done |
| 933 | §362 | `scanner` |  | scan_tokens, every_eof | done |
| 949 | §362 | `scanner` |  | every_eof | done |
| 959 | §362 | `scanner` |  | scan_tokens | done |
| 973 | §366 | `expand` |  | basic | placement only |
| 980 | §366 | `expand` | `expand` | cond | done |
| 987 | §366 | `expand` | `expand` | cond | done |
| 994 | §367 | `expand` |  | cond | done |
| 1001 | §377 | `expand` |  | scan_tokens | done |
| 1009 | §378 | `expand` |  | scan_tokens | done |
| 1016 | §382 | `expand` |  | marks | done |
| 1024 | §385 | `expand` |  | marks | done |
| 1030 | §385 | `expand` |  | marks | done |
| 1038 | §386 | `expand` |  | marks | done |
| 1049 | §389 | `expand` | `macro_call` | protected | done |
| 1056 | §409 | `scan` |  | basic | placement only |
| 1063 | §411 | `scan` |  | sparse arrays | doc only |
| 1070 | §411 | `scan` |  | sparse arrays | done |
| 1088 | §412 | `scan` |  | sparse arrays | done |
| 1097 | §413 | `scan` | `scan_something_internal` | basic | done |
| 1107 | §413 | `scan` | `scan_something_internal` | basic | done |
| 1113 | §415 | `scan` |  | sparse arrays | done |
| 1131 | §416 | `scan` |  | basic | done |
| 1139 | §416 | `scan` |  | basic | done |
| 1154 | §417 | `scan` |  | interaction_mode | done |
| 1161 | §417 | `scan` |  | basic | done |
| 1168 | §419 | `scan` |  | interaction_mode | done |
| 1176 | §420 | `scan` |  | sparse arrays | done |
| 1184 | §423 | `scan` |  | penalties | done |
| 1191 | §424 | `scan` |  | \lastnodetype | doc only |
| 1198 | §424 | `scan` |  | TeXXeT | doc only |
| 1207 | §424 | `scan` |  | TeXXeT | done |
| 1225 | §424 | `scan` |  | basic | done |
| 1231 | §424 | `scan` |  | basic | done |
| 1249 | §424 | `scan` |  | last_node_type | done |
| 1282 | §424 | `scan` |  | last_node_type | done |
| 1289 | §427 | `scan` |  | sparse arrays | done |
| 1311 | §427 | `scan` |  | sparse arrays | done |
| 1317 | §461 | `scan` |  | expr | placement only |
| 1325 | §464 | `build_tokens` |  | basic | placement only |
| 1332 | §465 | `build_tokens` | `the_toks` | unexpanded | done |
| 1339 | §465 | `build_tokens` | `the_toks` | unexpanded | done |
| 1347 | §465 | `build_tokens` | `the_toks` | unexpanded | doc only |
| 1353 | §468 | `build_tokens` |  | basic | done |
| 1361 | §468 | `build_tokens` |  | basic | done |
| 1370 | §469 | `build_tokens` |  | basic | done |
| 1377 | §471 | `build_tokens` |  | basic | done |
| 1384 | §472 | `build_tokens` |  | basic | done |
| 1391 | §478 | `build_tokens` |  | protected | done |
| 1401 | §482 | `build_tokens` | `read_toks` | read_line | done |
| 1407 | §483 | `build_tokens` |  | read_line | done |
| 1414 | §487 | `conditional` |  | cond | done |
| 1422 | §488 | `conditional` |  | cond | done |
| 1429 | §488 | `conditional` |  | cond | done |
| 1439 | §494 | `conditional` | `pass_text` | tracing | done |
| 1446 | §496 | `conditional` |  | tracing_nesting | done |
| 1454 | §498 | `conditional` | `conditional` | cond | done |
| 1466 | §501 | `conditional` |  | cond | done |
| 1473 | §505 | `conditional` |  | sparse arrays | done |
| 1479 | §510 | `conditional` |  | cond | done |
| 1486 | §510 | `conditional` |  | cond | doc only |
| 1493 | §536 | `files` |  | basic | done |
| 1502 | §581 | `tfm` | `char_warning` | tracing | done |
| 1511 | §581 | `tfm` | `char_warning` | tracing | done |
| 1519 | §616 | `shipout` |  | TeXXeT | doc only |
| 1542 | §616 | `shipout` |  | TeXXeT | done |
| 1558 | §619 | `shipout` | `hlist_out` | TeXXeT | done |
| 1565 | §619 | `shipout` | `hlist_out` | TeXXeT | done |
| 1574 | §619 | `shipout` | `hlist_out` | TeXXeT | done |
| 1581 | §620 | `shipout` |  | TeXXeT | done |
| 1588 | §622 | `shipout` |  | TeXXeT | done |
| 1595 | §622 | `shipout` |  | TeXXeT | done |
| 1602 | §622 | `shipout` |  | TeXXeT | done |
| 1608 | §623 | `shipout` |  | TeXXeT | done |
| 1615 | §623 | `shipout` |  | TeXXeT | done |
| 1621 | §625 | `shipout` |  | TeXXeT | done |
| 1632 | §625 | `shipout` |  | TeXXeT | done |
| 1642 | §626 | `shipout` |  | TeXXeT | done |
| 1649 | §626 | `shipout` |  | TeXXeT | done |
| 1657 | §628 | `shipout` |  | TeXXeT | done |
| 1664 | §632 | `shipout` |  | TeXXeT | done |
| 1671 | §633 | `shipout` |  | TeXXeT | done |
| 1681 | §637 | `shipout` |  | TeXXeT | done |
| 1690 | §638 | `shipout` | `ship_out` | TeXXeT | done |
| 1697 | §649 | `pack` | `hpack` | TeXXeT | done |
| 1704 | §649 | `pack` | `hpack` | TeXXeT | done |
| 1711 | §651 | `pack` |  | TeXXeT | done |
| 1720 | §687 | `math_struct` |  | middle | doc only |
| 1727 | §687 | `math_struct` |  | middle | done |
| 1734 | §696 | `math_struct` |  | middle | done |
| 1756 | §727 | `mlist` |  | middle | done |
| 1765 | §760 | `mlist` |  | middle | done |
| 1772 | §762 | `mlist` | `make_left_right` | middle | done |
| 1779 | §785 | `align` | `align_peek` | protected | done |
| 1787 | §791 | `align` | `fin_col` | protected | done |
| 1795 | §807 | `align` |  | TeXXeT | done |
| 1802 | §808 | `align` |  | TeXXeT | done |
| 1809 | §814 | `linebreak` |  | penalties | done |
| 1819 | §815 | `linebreak` | `line_break` | penalties | done |
| 1825 | §815 | `linebreak` |  | basic | placement only |
| 1833 | §816 | `linebreak` |  | last_line_fit | done |
| 1840 | §819 | `linebreak` |  | last_line_fit | done |
| 1846 | §827 | `linebreak` |  | last_line_fit | done |
| 1853 | §829 | `linebreak` | `try_break` | last_line_fit | done |
| 1859 | §845 | `linebreak` |  | last_line_fit | done |
| 1867 | §846 | `linebreak` |  | last_line_fit | done |
| 1874 | §851 | `linebreak` |  | last_line_fit | done |
| 1882 | §852 | `linebreak` |  | last_line_fit | done |
| 1893 | §855 | `linebreak` |  | last_line_fit | done |
| 1901 | §863 | `linebreak_post` |  | last_line_fit | done |
| 1908 | §864 | `linebreak_post` |  | last_line_fit | done |
| 1916 | §866 | `linebreak_post` |  | TeXXeT | done |
| 1923 | §876 | `linebreak_post` |  | penalties | done |
| 1929 | §877 | `linebreak_post` | `post_line_break` | penalties | done |
| 1935 | §877 | `linebreak_post` | `post_line_break` | TeXXeT | done |
| 1943 | §877 | `linebreak_post` | `post_line_break` | TeXXeT | done |
| 1950 | §879 | `linebreak_post` |  | TeXXeT | done |
| 1958 | §880 | `linebreak_post` |  | TeXXeT | done |
| 1970 | §881 | `linebreak_post` |  | TeXXeT | done |
| 1980 | §890 | `linebreak_post` |  | penalties | done |
| 2011 | §891 | `prehyph` |  | TeXXeT | doc only |
| 2018 | §891 | `prehyph` |  | hyph_codes | done |
| 2025 | §896 | `prehyph` |  | TeXXeT | done |
| 2032 | §896 | `prehyph` |  | hyph_codes | done |
| 2041 | §897 | `prehyph` |  | hyph_codes | done |
| 2052 | §898 | `prehyph` |  | hyph_codes | done |
| 2063 | §899 | `prehyph` |  | TeXXeT | done |
| 2070 | §934 | `hyphen` | `new_hyph_exceptions` | hyph_codes | done |
| 2076 | §934 | `hyphen` | `new_hyph_exceptions` | hyph_codes | done |
| 2088 | §937 | `hyphen` |  | hyph_codes | done |
| 2095 | §937 | `hyphen` |  | hyph_codes | done |
| 2101 | §952 | `trie_init` |  | hyph_codes | done |
| 2108 | §958 | `trie_init` |  | hyph_codes | done |
| 2114 | §958 | `trie_init` |  | hyph_codes | done |
| 2121 | §960 | `trie_init` | `new_patterns` | hyph_codes | done |
| 2129 | §966 | `trie_init` | `init_trie` | hyph_codes | done |
| 2136 | §968 | `vsplit` |  | saved_items | doc only |
| 2145 | §968 | `vsplit` | `prune_page_top` | saved_items | done |
| 2156 | §968 | `vsplit` | `prune_page_top` | saved_items | done |
| 2167 | §977 | `vsplit` | `vsplit` | marks, sparse arrays | done |
| 2174 | §977 | `vsplit` | `vsplit` | sparse arrays | done |
| 2180 | §977 | `vsplit` | `vsplit` | marks, saved_items | done |
| 2189 | §977 | `vsplit` | `vsplit` | saved_items | done |
| 2196 | §977 | `vsplit` | `vsplit` | sparse arrays | done |
| 2204 | §979 | `vsplit` |  | marks | done |
| 2211 | §982 | `page` |  | last_node_type | done |
| 2218 | §982 | `page` |  | last_node_type | done |
| 2225 | §991 | `page` |  | last_node_type | done |
| 2232 | §996 | `page` |  | last_node_type | done |
| 2239 | §999 | `page` |  | saved_items | done |
| 2250 | §1012 | `page` | `fire_up` | marks | done |
| 2258 | §1012 | `page` | `fire_up` | marks | done |
| 2266 | §1014 | `page` |  | marks | done |
| 2274 | §1021 | `page` |  | saved_items | done |
| 2280 | §1023 | `page` |  | saved_items | done |
| 2287 | §1026 | `page` |  | saved_items | done |
| 2294 | §1070 | `build_boxes` | `normal_paragraph` | penalties | done |
| 2302 | §1071 | `build_boxes` |  | sparse arrays | doc only |
| 2316 | §1071 | `build_boxes` |  | sparse arrays | done |
| 2325 | §1075 | `build_boxes` | `box_end` | sparse arrays | done |
| 2332 | §1077 | `build_boxes` |  | sparse arrays | done |
| 2347 | §1079 | `build_boxes` | `begin_box` | TeXXeT | done |
| 2356 | §1079 | `build_boxes` | `begin_box` | sparse arrays | done |
| 2372 | §1080 | `build_boxes` |  | TeXXeT | done |
| 2400 | §1080 | `build_boxes` |  | TeXXeT | done |
| 2413 | §1081 | `build_boxes` |  | TeXXeT | done |
| 2431 | §1082 | `build_boxes` |  | sparse arrays | done |
| 2437 | §1096 | `build_boxes` |  | penalties, TeXXeT | done |
| 2446 | §1101 | `build_boxes` | `make_mark` | marks | done |
| 2457 | §1105 | `build_boxes` | `delete_last` | TeXXeT | done |
| 2466 | §1105 | `build_boxes` | `delete_last` | TeXXeT | done |
| 2484 | §1108 | `build_boxes` |  | saved_items | done |
| 2491 | §1110 | `build_boxes` | `unpackage` | saved_items | done |
| 2497 | §1110 | `build_boxes` | `unpackage` | saved_items, sparse arrays | done |
| 2504 | §1110 | `build_boxes` | `unpackage` | sparse arrays | done |
| 2510 | §1110 | `build_boxes` | `unpackage` | saved_items | done |
| 2517 | §1130 | `build_boxes` |  | TeXXeT | done |
| 2524 | §1138 | `build_math` | `init_math` | TeXXeT | done |
| 2537 | §1145 | `build_math` |  | TeXXeT, penalties | done |
| 2549 | §1145 | `build_math` |  | TeXXeT | done |
| 2557 | §1146 | `build_math` |  | TeXXeT | done |
| 2564 | §1146 | `build_math` |  | TeXXeT | done |
| 2571 | §1147 | `build_math` |  | TeXXeT | done |
| 2578 | §1185 | `build_math` |  | middle | done |
| 2590 | §1189 | `build_math` |  | middle | done |
| 2597 | §1191 | `build_math` | `math_left_right` | middle | done |
| 2606 | §1191 | `build_math` | `math_left_right` | middle | done |
| 2625 | §1191 | `build_math` | `math_left_right` | middle | done |
| 2631 | §1192 | `build_math` |  | middle | done |
| 2648 | §1194 | `build_math` | `after_math` | TeXXeT | done |
| 2655 | §1194 | `build_math` | `after_math` | TeXXeT | done |
| 2662 | §1194 | `build_math` | `after_math` | TeXXeT | done |
| 2669 | §1194 | `build_math` | `after_math` | TeXXeT | done |
| 2676 | §1199 | `build_math` |  | TeXXeT | done |
| 2683 | §1199 | `build_math` |  | TeXXeT | done |
| 2690 | §1202 | `build_math` |  | TeXXeT | done |
| 2697 | §1203 | `build_math` |  | TeXXeT | done |
| 2703 | §1204 | `build_math` |  | TeXXeT | done |
| 2709 | §1205 | `build_math` |  | TeXXeT | done |
| 2716 | §1206 | `build_math` |  | TeXXeT | done |
| 2723 | §1208 | `mode_indep` |  | protected | doc only |
| 2732 | §1209 | `mode_indep` |  | protected | done |
| 2739 | §1211 | `mode_indep` | `prefixed_command` | tracing | done |
| 2746 | §1212 | `mode_indep` |  | protected | done |
| 2754 | §1213 | `mode_indep` |  | protected | done |
| 2775 | §1213 | `mode_indep` |  | protected | doc only |
| 2780 | §1218 | `mode_indep` |  | protected | done |
| 2791 | §1221 | `mode_indep` |  | sparse arrays | done |
| 2800 | §1224 | `mode_indep` |  | sparse arrays | done |
| 2814 | §1225 | `mode_indep` |  | read_line | done |
| 2820 | §1225 | `mode_indep` |  | read_line | done |
| 2826 | §1226 | `mode_indep` |  | sparse arrays | done |
| 2846 | §1226 | `mode_indep` |  | sparse arrays | done |
| 2856 | §1226 | `mode_indep` |  | sparse arrays | done |
| 2862 | §1227 | `mode_indep` |  | sparse arrays | done |
| 2894 | §1236 | `mode_indep` | `do_register_command` | sparse arrays | done |
| 2903 | §1236 | `mode_indep` | `do_register_command` | sparse arrays | done |
| 2911 | §1237 | `mode_indep` |  | sparse arrays | done |
| 2924 | §1237 | `mode_indep` |  | sparse arrays | done |
| 2934 | §1238 | `mode_indep` |  | sparse arrays | done |
| 2940 | §1239 | `mode_indep` |  | sparse arrays | done |
| 2946 | §1240 | `mode_indep` |  | sparse arrays | done |
| 2958 | §1241 | `mode_indep` |  | sparse arrays | done |
| 2970 | §1246 | `mode_indep` | `alter_integer` | interaction_mode | done |
| 2982 | §1247 | `mode_indep` | `alter_box_dimen` | sparse arrays | done |
| 2994 | §1248 | `mode_indep` |  | penalties | done |
| 3010 | §1248 | `mode_indep` |  | penalties | done |
| 3016 | §1257 | `mode_indep` | `new_font` | tracing | done |
| 3022 | §1292 | `mode_indep` |  | show_groups | done |
| 3029 | §1293 | `mode_indep` | `show_whatever` | show_ifs | done |
| 3039 | §1293 | `mode_indep` | `show_whatever` | show_groups | done |
| 3046 | §1295 | `mode_indep` |  | protected | done |
| 3061 | §1296 | `mode_indep` |  | sparse arrays | done |
| 3072 | §1307 | `dump` |  | basic | done |
| 3079 | §1308 | `dump` |  | basic | done |
| 3086 | §1311 | `dump` |  | sparse arrays | done |
| 3093 | §1312 | `dump` |  | sparse arrays | done |
| 3101 | §1324 | `dump` |  | hyph_codes | done |
| 3108 | §1325 | `dump` |  | hyph_codes | done |
| 3115 | §1335 | `main_program` | `final_cleanup` | tracing | done |
| 3122 | §1335 | `main_program` | `final_cleanup` | marks, saved_items | done |
| 3131 | §1336 | `main_program` | `init_prim` | basic | done |
| 3138 | §1337 | `main_program` |  | basic | done |
| 3145 | §1337 | `main_program` |  | basic | done |
| 3152 | §1362 | `extensions` | `adv_past` | hyph_codes | done |
