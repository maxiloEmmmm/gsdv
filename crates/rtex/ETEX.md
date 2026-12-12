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

| Module | etex.web sections | Contents | Owner |
|---|---|---|---|
| `etex_mode` | §1379–§1391, §1394–§1405 | `eTeX_ex`, `eTeX_state`, `eTeX_enabled`, `Generate all e-TeX primitives`, item codes of `\currentgrouplevel` … `\parshapedimen` | S (done) |
| `etex_trace` | §1392–§1393, §1406–§1412, §1420–§1422, §1508–§1512 | `print_group`, `group_trace`, `show_save_groups`, `print_if_line`, `group_warning`, `if_warning`, `file_warning` | E (done) |
| `etex_tokens` | §1413–§1419 | `scan_general_text`, `\showtokens`, `\unexpanded`, `\detokenize` | M (done) |
| `etex_texxet` | §1428–§1481 | `\middle`, glue rounding, TeX--XeT: LR stack, `new_edge`, `reverse`, `just_copy`, `just_reverse`, `app_display` | B (done) |
| `etex_pseudo` | §1482–§1496 | `\scantokens` (`pseudo_start`, `pseudo_input`, `pseudo_close`), `\readline` | M (done) |
| `etex_cond` | §1497–§1507 | `\unless`, `\ifdefined`, `\ifcsname`, `\iffontchar`, `\protected`, `get_x_or_protected` | M (done) |
| `etex_expr` | §1513–§1543 | `scan_expr`, `scan_normal_glue`, `scan_mu_glue`, `add_or_sub`, `quotient`, `fract`, glue item codes | D (done) |
| `etex_sparse` | §1544–§1576 | registers 256…32767 and mark classes: `find_sa_element`, `new_index`, `delete_sa_ref`, `print_sa_num`, `show_sa`, `do_marks`, `sa_save`, `sa_destroy`, `sa_def`, `sa_w_def`, `gsa_def`, `gsa_w_def`, `sa_restore`; `fetch_box`, `change_box`, `sa_define`, `sa_word_define` | A (done) |
| `etex_para` | §1577–§1601 | `\lastlinefit`, `\savinghyphcodes` (`set_hyph_index`, `set_lc_code`), `\savingvdiscards` (`page_disc`, `split_disc`), penalties arrays | C (done) |
| `pdftex` | pdftex.web §442, §443, §450, §494–§498, §673, §680, §686, §687, §708, §1537, §1555, §1584 | `\expanded`, `\pdfstrcmp` (`scan_pdf_ext_toks`, `compare_strings`); `\pdffilesize`, `\pdfelapsedtime`, `\pdfshellescape` (LaTeX phase) | M (done) |

Every procedure that is not ported yet calls `self.unported(N)` with its
etex.web section, a fatal stop that names the section. All e-TeX globals
are fields of `Globals` (globals.rs, §982, §1383–§1594); the eqtb layout,
the new parameters (`\tracingassigns` … `\TeXXeTstate`, `\everyeof`, the
penalties arrays) and all primitives, `print_cmd_chr` cases and
`print_param` names are in place.

## Work packages

Owners: **S** = skeleton (done), **M** = main e-TeX agent, **A**–**E** =
parallel agents. Each package owns its module(s) above plus the
change blocks marked with its letter in the table below; it edits only
those places. Compatibility mode is correct in the skeleton (the trip
test passes) and must stay so: where a package replaces tex.web code that
compatibility mode runs (e.g. B's §1145–§1147 in `init_math`), etex.ch's
version must give the same results there.

- **A — sparse arrays and mark classes** (`etex_sparse`, 28 blocks).
  Notes: §141 makes `mark_ptr` a `link` field (`mark_class=info(p+1)`) and
  §142 keeps `adjust_ptr` as `.int` — change both together with §1101
  `make_mark` (which sets `mark_class`); §1071 moves `ship_out_flag` /
  `leader_flag` and adds `global_box_flag` — update §1075/§1077/§1241 and
  `show_save_groups`' box context (E) consistently. `scan_register_num`,
  `fetch_box`, `change_box`, `sa_define`, `sa_def_box`, `sa_word_define`,
  §415/§420/§427, §1221/§1224/§1226/§1227/§1236–§1240 and the register
  `print_cmd_chr` cases are done.
- **B — TeX--XeT and `\middle`** (`etex_texxet`, 64 blocks: shipout, pack,
  post_line_break, prehyph, build_boxes, build_math, mlist, align,
  display). Notes: `line_break(d: bool)` is done (C's §815/§876/§890);
  `find_effective_tail` (§424) is in scan.rs; §1080/§1105 also need the
  `fetch_effective_tail` macro. §1454 is the compiled `reverse` (the
  "NEW VERSION" §1455–§1458 is inside a WEB meta-comment `@{…@}`).
  `LR_save`, `LR_box` and `delim_ptr` are parameterless macros for
  `eTeX_aux` and so are expanded in place (`self.cur_list.etex_aux_field`
  with the macro name in a comment), like `tail` and `loc`.
- **C — paragraph and page** (`etex_para`, 35 blocks): `\lastlinefit`
  (`active_node_size` becomes the global of §1577, constant
  `active_node_size_normal`), `\savinghyphcodes` (dump of `hyph_start`
  done), `\savingvdiscards` / `\pagediscards` / `\splitdiscards`.
  Penalties arrays (§233, §423, §890, §1070, §1248) and `last_node_type`
  (§424, §982, §991, §996) are done. Status: all blocks done; §1581
  calls D's `fract` (§1534), so `\lastlinefit` with an adjusted last
  line needs package D. `tests/cases/etex_para.tex` covers the rest.
- **D — expressions** (`etex_expr`): the procedures of §1517–§1534 and
  their macros. The calls from `scan_something_internal` (§1515, §1538,
  §1539, §1542, §1543) are done. Status: done. etex.ch's
  `expand_depth_count`/`expand_depth` check in `scan_expr` is left out:
  both are web2c tex.ch variables that tex.web and etex.ch never declare.
- **E — tracing** (`etex_trace`, 23 blocks): `\tracingassigns`
  (`assign_trace`, `restore_trace` §277–§284), `\tracinggroups`
  (`new_save_level`, `unsave`: in extended mode `save_stack` gets an
  extra line-number word), `\tracingifs`, `\tracingnesting`,
  `\showgroups`, `\showifs`, `\tracingcommands>2`, `\tracinglostchars>1`,
  the optimized `\aftergroup` (§281/§326).
- **M — expansion and token lists** (`etex_tokens`, `etex_pseudo`,
  `etex_cond`, `pdftex`, 31 blocks): `\protected`, `\unless`,
  `\ifdefined`, `\ifcsname`, `\iffontchar`, `\scantokens`, `\readline`,
  `\everyeof`, `\unexpanded`, `\detokenize`, `\showtokens`,
  `\interactionmode`, `\eTeXrevision`, `\expanded`, `\pdfstrcmp`. Done.

## Tests

`tests/e2e/third_party/rtex_etrip.sh` runs the e-TRIP test (etripman.tex,
TeX Live's etrip masters); the allowed differences are listed in the
README ("e-TRIP test").

`tests/cases/etex_*.tex` run in extended mode (`compare.rs` passes the
first line `*NAME`); `rtex_tectonic.sh` does the same and compares them
with Tectonic (XeTeX, always extended). `etex_expand` and `etex_show`
agree with Tectonic line for line, and so does `etex_numexpr` (expected
files from Tectonic).

Hot spots touched by several packages (merge with care): `scan.rs`
`scan_something_internal` (done in S), `mode_indep.rs` `prefixed_command`
(A: §1241; M: §1212/§1213/§1218/§1225; E: §1211), `build_boxes.rs`
(A, B, C), `build_math.rs` (B), `save.rs` (A: §275/§282, E: §273–§284),
`main_program.rs` `final_cleanup` (A, E), `page.rs`/`vsplit.rs` (A, C).

## Change blocks

`etex.ch line` is the line of the `@x`; `§` the tex.web section changed;
status `doc only` means commentary, `placement only` the position of a
Pascal declaration group (no Rust code).

| etex.ch line | § | rtex module | procedure | etex.ch tag | owner | status |
|---|---|---|---|---|---|---|
| 21 | — | `constants` |  | this is e-TeX | M | doc only |
| 55 | — | `constants` |  | history | M | doc only |
| 120 | — | `constants` |  | logo, TeXXeT | B | doc only |
| 150 | — | `constants` |  | bug fix (print only changed modules) | M | doc only |
| 157 | — | `constants` |  | basic | M | doc only |
| 168 | §1 | `constants` |  | this is e-TeX | M | doc only |
| 175 | §2 | `constants` |  | basic | M | doc only |
| 182 | §2 | `constants` |  | basic | M | doc only |
| 192 | §2 | `constants` |  | basic | M | done (skeleton) |
| 213 | §3 | `constants` |  | basic | M | doc only |
| 220 | §15 | `constants` |  | basic | M | done (skeleton) |
| 230 | §135 | `nodes` |  | TeXXeT | B | doc only |
| 237 | §141 | `nodes` |  | marks | A | doc only |
| 245 | §141 | `nodes` |  | marks | A | done |
| 252 | §142 | `nodes` |  | marks | A | done |
| 259 | §147 | `nodes` |  | TeXXeT | B | doc only |
| 270 | §147 | `nodes` |  | TeXXeT | B | done (skeleton) |
| 290 | §175 | `display` |  | TeXXeT | B | done |
| 297 | §184 | `display` |  | TeXXeT | B | done |
| 306 | §192 | `display` |  | TeXXeT | B | done |
| 319 | §196 | `display` |  | marks | A | done |
| 329 | §208 | `commands` |  | saved_items | C | doc only |
| 336 | §208 | `commands` |  | TeXXeT | B | doc only |
| 343 | §208 | `commands` |  | middle | B | doc only |
| 350 | §209 | `commands` |  | basic | M | doc only |
| 357 | §209 | `commands` |  | penalties | C | doc only |
| 364 | §209 | `commands` |  | protected | M | doc only |
| 371 | §209 | `commands` |  | read_line | M | doc only |
| 378 | §210 | `commands` |  | scan_tokens | M | doc only |
| 385 | §210 | `commands` |  | unexpanded | M | doc only |
| 392 | §212 | `nest` |  | basic | M | done (skeleton) |
| 405 | §212 | `nest` |  | basic | M | done (skeleton) |
| 412 | §213 | `nest` |  | basic | M | done (skeleton) |
| 422 | §215 | `nest` |  | basic | M | done (skeleton) |
| 429 | §216 | `nest` | `push_nest` | basic | M | done (skeleton) |
| 436 | §230 | `eqtb` |  | basic, every_eof | M | done (skeleton) |
| 448 | §230 | `eqtb` |  | basic, penalties | C | done (skeleton) |
| 462 | §231 | `eqtb` |  | basic | M | done (skeleton) |
| 469 | §232 | `eqtb` |  | penalties | C | done (skeleton) |
| 477 | §233 | `eqtb` |  | penalties | C | done (skeleton) |
| 492 | §236 | `eqtb` |  | basic | M | done (skeleton) |
| 513 | §236 | `eqtb` |  | basic | M | done (skeleton) |
| 529 | §237 | `eqtb` | `print_param` | basic | M | done (skeleton) |
| 536 | §264 | `hash` | `primitive` | basic | M | done (skeleton) |
| 542 | §264 | `hash` | `primitive` | basic | M | done (skeleton) |
| 555 | §265 | `hash` |  | penalties | C | done (skeleton) |
| 561 | §265 | `hash` |  | sparse arrays | A | done (skeleton) |
| 567 | §266 | `hash` |  | cond | M | done (skeleton) |
| 574 | §266 | `hash` |  | marks | A | done (skeleton) |
| 582 | §266 | `hash` |  | read_line | M | done (skeleton) |
| 589 | §266 | `hash` |  | penalties | C | done (skeleton) |
| 598 | §266 | `hash` |  | unexpanded | M | done (skeleton) |
| 605 | §266 | `hash` |  | sparse arrays | A | done (skeleton) |
| 611 | §266 | `hash` |  | TeXXeT | B | done (skeleton) |
| 618 | §268 | `save` |  | sparse arrays | A | doc only |
| 624 | §268 | `save` |  | tracing | E | doc only |
| 637 | §268 | `save` |  | basic | M | done (skeleton) |
| 646 | §273 | `save` |  | tracing | E | doc only |
| 652 | §273 | `save` | `check_full_save_stack` | tracing | E | done |
| 658 | §274 | `save` | `new_save_level` | tracing | E | done |
| 667 | §274 | `save` | `new_save_level` | tracing | E | done |
| 675 | §275 | `save` | `eq_destroy` | sparse arrays | A | done |
| 682 | §277 | `save` |  | tracing | E | done |
| 691 | §277 | `save` | `eq_define` | tracing | E | done |
| 703 | §277 | `save` | `eq_define` | tracing | E | doc only |
| 710 | §278 | `save` | `eq_word_define` | tracing | E | done |
| 722 | §278 | `save` | `eq_word_define` | tracing | E | doc only |
| 729 | §279 | `save` | `geq_define` | tracing | E | done |
| 740 | §279 | `save` | `geq_word_define` | tracing | E | done |
| 749 | §281 | `save` |  | tracing | E | placement only |
| 755 | §281 | `save` | `unsave` | optimized \aftergroup | E | done |
| 763 | §282 | `save` |  | sparse arrays | A | done |
| 772 | §282 | `save` |  | tracing | E | done |
| 782 | §284 | `save` |  | tracing | E | placement only |
| 788 | §289 | `tokens` |  | protected | M | done (skeleton) |
| 795 | §294 | `tokens` |  | protected | M | done (M) |
| 801 | §296 | `tokens` | `print_meaning` | marks | A | done |
| 807 | §298 | `syntax` | `print_cmd_chr` | protected | M | done (skeleton) |
| 814 | §299 | `syntax` | `show_cur_cmd_chr` | tracing | E | done |
| 823 | §299 | `syntax` | `show_cur_cmd_chr` | tracing | E | done |
| 845 | §303 | `input_stack` | `show_context` | scan_tokens | M | doc only |
| 853 | §307 | `input_stack` |  | basic, every_eof | M | doc only |
| 864 | §307 | `input_stack` |  | basic | M | done (skeleton) |
| 875 | §311 | `input_stack` | `show_context` | scan_tokens | M | done (M) |
| 881 | §313 | `input_stack` |  | scan_tokens | M | done (M) |
| 889 | §314 | `input_stack` |  | basic | M | done (skeleton) |
| 896 | §326 | `input_maint` |  | optimized \aftergroup | E | done |
| 911 | §328 | `input_maint` | `begin_file_reading` | every_eof, tracing_nesting | M | done (M) |
| 919 | §329 | `input_maint` | `end_file_reading` | scan_tokens | M | done (M) |
| 926 | §331 | `input_maint` |  | tracing_nesting | E | done |
| 933 | §362 | `scanner` |  | scan_tokens, every_eof | M | done (M) |
| 949 | §362 | `scanner` |  | every_eof | M | done (M) |
| 959 | §362 | `scanner` |  | scan_tokens | M | done (M) |
| 973 | §366 | `expand` |  | basic | M | placement only |
| 980 | §366 | `expand` | `expand` | cond | M | done (M) |
| 987 | §366 | `expand` | `expand` | cond | M | done (M) |
| 994 | §367 | `expand` |  | cond | M | done (M) |
| 1001 | §377 | `expand` |  | scan_tokens | M | done (skeleton) |
| 1009 | §378 | `expand` |  | scan_tokens | M | done (M) |
| 1016 | §382 | `expand` |  | marks | A | done (skeleton) |
| 1024 | §385 | `expand` |  | marks | A | done (skeleton) |
| 1030 | §385 | `expand` |  | marks | A | done (skeleton) |
| 1038 | §386 | `expand` |  | marks | A | done |
| 1049 | §389 | `expand` | `macro_call` | protected | M | done (M) |
| 1056 | §409 | `scan` |  | basic | M | placement only |
| 1063 | §411 | `scan` |  | sparse arrays | A | doc only |
| 1070 | §411 | `scan` |  | sparse arrays | A | done (skeleton) |
| 1088 | §412 | `scan` |  | sparse arrays | A | done (skeleton) |
| 1097 | §413 | `scan` | `scan_something_internal` | basic | M | done (skeleton) |
| 1107 | §413 | `scan` | `scan_something_internal` | basic | M | done (skeleton) |
| 1113 | §415 | `scan` |  | sparse arrays | A | done (skeleton) |
| 1131 | §416 | `scan` |  | basic | M | done (skeleton) |
| 1139 | §416 | `scan` |  | basic | M | done (skeleton) |
| 1154 | §417 | `scan` |  | interaction_mode | M | done (skeleton) |
| 1161 | §417 | `scan` |  | basic | M | done (skeleton) |
| 1168 | §419 | `scan` |  | interaction_mode | M | done (skeleton) |
| 1176 | §420 | `scan` |  | sparse arrays | A | done (skeleton) |
| 1184 | §423 | `scan` |  | penalties | C | done (skeleton) |
| 1191 | §424 | `scan` |  | \lastnodetype | C | doc only |
| 1198 | §424 | `scan` |  | TeXXeT | B | doc only |
| 1207 | §424 | `scan` |  | TeXXeT | B | done (skeleton) |
| 1225 | §424 | `scan` |  | basic | M | done (skeleton) |
| 1231 | §424 | `scan` |  | basic | M | done (skeleton) |
| 1249 | §424 | `scan` |  | last_node_type | C | done (skeleton) |
| 1282 | §424 | `scan` |  | last_node_type | C | done (skeleton) |
| 1289 | §427 | `scan` |  | sparse arrays | A | done (skeleton) |
| 1311 | §427 | `scan` |  | sparse arrays | A | done (skeleton) |
| 1317 | §461 | `scan` |  | expr | D | placement only |
| 1325 | §464 | `build_tokens` |  | basic | M | placement only |
| 1332 | §465 | `build_tokens` | `the_toks` | unexpanded | M | done (M) |
| 1339 | §465 | `build_tokens` | `the_toks` | unexpanded | M | done (M) |
| 1347 | §465 | `build_tokens` | `the_toks` | unexpanded | M | doc only |
| 1353 | §468 | `build_tokens` |  | basic | M | done (skeleton) |
| 1361 | §468 | `build_tokens` |  | basic | M | done (skeleton) |
| 1370 | §469 | `build_tokens` |  | basic | M | done (skeleton) |
| 1377 | §471 | `build_tokens` |  | basic | M | done (M) |
| 1384 | §472 | `build_tokens` |  | basic | M | done (M) |
| 1391 | §478 | `build_tokens` |  | protected | M | done (M) |
| 1401 | §482 | `build_tokens` | `read_toks` | read_line | M | done (M) |
| 1407 | §483 | `build_tokens` |  | read_line | M | done (M) |
| 1414 | §487 | `conditional` |  | cond | M | done (skeleton) |
| 1422 | §488 | `conditional` |  | cond | M | done (skeleton) |
| 1429 | §488 | `conditional` |  | cond | M | done (skeleton) |
| 1439 | §494 | `conditional` | `pass_text` | tracing | E | done |
| 1446 | §496 | `conditional` |  | tracing_nesting | E | done |
| 1454 | §498 | `conditional` | `conditional` | cond | M | done (M) |
| 1466 | §501 | `conditional` |  | cond | M | done (M) |
| 1473 | §505 | `conditional` |  | sparse arrays | A | done |
| 1479 | §510 | `conditional` |  | cond | M | done (M) |
| 1486 | §510 | `conditional` |  | cond | M | doc only |
| 1493 | §536 | `files` |  | basic | M | done (skeleton) |
| 1502 | §581 | `tfm` | `char_warning` | tracing | E | done |
| 1511 | §581 | `tfm` | `char_warning` | tracing | E | done |
| 1519 | §616 | `shipout` |  | TeXXeT | B | doc only |
| 1542 | §616 | `shipout` |  | TeXXeT | B | done (skeleton) |
| 1558 | §619 | `shipout` | `hlist_out` | TeXXeT | B | done |
| 1565 | §619 | `shipout` | `hlist_out` | TeXXeT | B | done |
| 1574 | §619 | `shipout` | `hlist_out` | TeXXeT | B | done |
| 1581 | §620 | `shipout` |  | TeXXeT | B | done |
| 1588 | §622 | `shipout` |  | TeXXeT | B | done |
| 1595 | §622 | `shipout` |  | TeXXeT | B | done |
| 1602 | §622 | `shipout` |  | TeXXeT | B | done |
| 1608 | §623 | `shipout` |  | TeXXeT | B | done |
| 1615 | §623 | `shipout` |  | TeXXeT | B | done |
| 1621 | §625 | `shipout` |  | TeXXeT | B | done |
| 1632 | §625 | `shipout` |  | TeXXeT | B | done |
| 1642 | §626 | `shipout` |  | TeXXeT | B | done |
| 1649 | §626 | `shipout` |  | TeXXeT | B | done |
| 1657 | §628 | `shipout` |  | TeXXeT | B | done |
| 1664 | §632 | `shipout` |  | TeXXeT | B | done |
| 1671 | §633 | `shipout` |  | TeXXeT | B | done |
| 1681 | §637 | `shipout` |  | TeXXeT | B | done |
| 1690 | §638 | `shipout` | `ship_out` | TeXXeT | B | done |
| 1697 | §649 | `pack` | `hpack` | TeXXeT | B | done |
| 1704 | §649 | `pack` | `hpack` | TeXXeT | B | done |
| 1711 | §651 | `pack` |  | TeXXeT | B | done |
| 1720 | §687 | `math_struct` |  | middle | B | doc only |
| 1727 | §687 | `math_struct` |  | middle | B | done (skeleton) |
| 1734 | §696 | `math_struct` |  | middle | B | done |
| 1756 | §727 | `mlist` |  | middle | B | done |
| 1765 | §760 | `mlist` |  | middle | B | done |
| 1772 | §762 | `mlist` | `make_left_right` | middle | B | done |
| 1779 | §785 | `align` | `align_peek` | protected | M | done (M) |
| 1787 | §791 | `align` | `fin_col` | protected | M | done (M) |
| 1795 | §807 | `align` |  | TeXXeT | B | done |
| 1802 | §808 | `align` |  | TeXXeT | B | done |
| 1809 | §814 | `linebreak` |  | penalties | C | done (skeleton) |
| 1819 | §815 | `linebreak` | `line_break` | penalties | C | done (skeleton) |
| 1825 | §815 | `linebreak` |  | basic | M | placement only |
| 1833 | §816 | `linebreak` |  | last_line_fit | C | done |
| 1840 | §819 | `linebreak` |  | last_line_fit | C | done |
| 1846 | §827 | `linebreak` |  | last_line_fit | C | done |
| 1853 | §829 | `linebreak` | `try_break` | last_line_fit | C | done |
| 1859 | §845 | `linebreak` |  | last_line_fit | C | done |
| 1867 | §846 | `linebreak` |  | last_line_fit | C | done |
| 1874 | §851 | `linebreak` |  | last_line_fit | C | done |
| 1882 | §852 | `linebreak` |  | last_line_fit | C | done |
| 1893 | §855 | `linebreak` |  | last_line_fit | C | done |
| 1901 | §863 | `linebreak_post` |  | last_line_fit | C | done |
| 1908 | §864 | `linebreak_post` |  | last_line_fit | C | done |
| 1916 | §866 | `linebreak_post` |  | TeXXeT | B | done |
| 1923 | §876 | `linebreak_post` |  | penalties | C | done (skeleton) |
| 1929 | §877 | `linebreak_post` | `post_line_break` | penalties | C | done (skeleton) |
| 1935 | §877 | `linebreak_post` | `post_line_break` | TeXXeT | B | done |
| 1943 | §877 | `linebreak_post` | `post_line_break` | TeXXeT | B | done |
| 1950 | §879 | `linebreak_post` |  | TeXXeT | B | done |
| 1958 | §880 | `linebreak_post` |  | TeXXeT | B | done |
| 1970 | §881 | `linebreak_post` |  | TeXXeT | B | done |
| 1980 | §890 | `linebreak_post` |  | penalties | C | done (skeleton) |
| 2011 | §891 | `prehyph` |  | TeXXeT | B | doc only |
| 2018 | §891 | `prehyph` |  | hyph_codes | C | done |
| 2025 | §896 | `prehyph` |  | TeXXeT | B | done |
| 2032 | §896 | `prehyph` |  | hyph_codes | C | done |
| 2041 | §897 | `prehyph` |  | hyph_codes | C | done |
| 2052 | §898 | `prehyph` |  | hyph_codes | C | done |
| 2063 | §899 | `prehyph` |  | TeXXeT | B | done |
| 2070 | §934 | `hyphen` | `new_hyph_exceptions` | hyph_codes | C | done |
| 2076 | §934 | `hyphen` | `new_hyph_exceptions` | hyph_codes | C | done |
| 2088 | §937 | `hyphen` |  | hyph_codes | C | done |
| 2095 | §937 | `hyphen` |  | hyph_codes | C | done |
| 2101 | §952 | `trie_init` |  | hyph_codes | C | done |
| 2108 | §958 | `trie_init` |  | hyph_codes | C | done |
| 2114 | §958 | `trie_init` |  | hyph_codes | C | done |
| 2121 | §960 | `trie_init` | `new_patterns` | hyph_codes | C | done |
| 2129 | §966 | `trie_init` | `init_trie` | hyph_codes | C | done |
| 2136 | §968 | `vsplit` |  | saved_items | C | doc only |
| 2145 | §968 | `vsplit` | `prune_page_top` | saved_items | C | done |
| 2156 | §968 | `vsplit` | `prune_page_top` | saved_items | C | done |
| 2167 | §977 | `vsplit` | `vsplit` | marks, sparse arrays | A | done |
| 2174 | §977 | `vsplit` | `vsplit` | sparse arrays | A | done |
| 2180 | §977 | `vsplit` | `vsplit` | marks, saved_items | A | done |
| 2189 | §977 | `vsplit` | `vsplit` | saved_items | C | done |
| 2196 | §977 | `vsplit` | `vsplit` | sparse arrays | A | done |
| 2204 | §979 | `vsplit` |  | marks | A | done |
| 2211 | §982 | `page` |  | last_node_type | C | done (skeleton) |
| 2218 | §982 | `page` |  | last_node_type | C | done (skeleton) |
| 2225 | §991 | `page` |  | last_node_type | C | done (skeleton) |
| 2232 | §996 | `page` |  | last_node_type | C | done (skeleton) |
| 2239 | §999 | `page` |  | saved_items | C | done |
| 2250 | §1012 | `page` | `fire_up` | marks | A | done |
| 2258 | §1012 | `page` | `fire_up` | marks | A | done |
| 2266 | §1014 | `page` |  | marks | A | done |
| 2274 | §1021 | `page` |  | saved_items | C | done |
| 2280 | §1023 | `page` |  | saved_items | C | done |
| 2287 | §1026 | `page` |  | saved_items | C | done |
| 2294 | §1070 | `build_boxes` | `normal_paragraph` | penalties | C | done (skeleton) |
| 2302 | §1071 | `build_boxes` |  | sparse arrays | A | doc only |
| 2316 | §1071 | `build_boxes` |  | sparse arrays | A | done |
| 2325 | §1075 | `build_boxes` | `box_end` | sparse arrays | A | done |
| 2332 | §1077 | `build_boxes` |  | sparse arrays | A | done |
| 2347 | §1079 | `build_boxes` | `begin_box` | TeXXeT | B | done |
| 2356 | §1079 | `build_boxes` | `begin_box` | sparse arrays | A | done |
| 2372 | §1080 | `build_boxes` |  | TeXXeT | B | done |
| 2400 | §1080 | `build_boxes` |  | TeXXeT | B | done |
| 2413 | §1081 | `build_boxes` |  | TeXXeT | B | done |
| 2431 | §1082 | `build_boxes` |  | sparse arrays | A | done |
| 2437 | §1096 | `build_boxes` |  | penalties, TeXXeT | C | done (skeleton) |
| 2446 | §1101 | `build_boxes` | `make_mark` | marks | A | done |
| 2457 | §1105 | `build_boxes` | `delete_last` | TeXXeT | B | done |
| 2466 | §1105 | `build_boxes` | `delete_last` | TeXXeT | B | done |
| 2484 | §1108 | `build_boxes` |  | saved_items | C | done (skeleton) |
| 2491 | §1110 | `build_boxes` | `unpackage` | saved_items | C | done |
| 2497 | §1110 | `build_boxes` | `unpackage` | saved_items, sparse arrays | A | done (fetch_box part; `Handle saved items` is C's) |
| 2504 | §1110 | `build_boxes` | `unpackage` | sparse arrays | A | done |
| 2510 | §1110 | `build_boxes` | `unpackage` | saved_items | C | done |
| 2517 | §1130 | `build_boxes` |  | TeXXeT | B | done |
| 2524 | §1138 | `build_math` | `init_math` | TeXXeT | B | done |
| 2537 | §1145 | `build_math` |  | TeXXeT, penalties | B | done |
| 2549 | §1145 | `build_math` |  | TeXXeT | B | done |
| 2557 | §1146 | `build_math` |  | TeXXeT | B | done |
| 2564 | §1146 | `build_math` |  | TeXXeT | B | done |
| 2571 | §1147 | `build_math` |  | TeXXeT | B | done |
| 2578 | §1185 | `build_math` |  | middle | B | done |
| 2590 | §1189 | `build_math` |  | middle | B | done (skeleton) |
| 2597 | §1191 | `build_math` | `math_left_right` | middle | B | done |
| 2606 | §1191 | `build_math` | `math_left_right` | middle | B | done |
| 2625 | §1191 | `build_math` | `math_left_right` | middle | B | done |
| 2631 | §1192 | `build_math` |  | middle | B | done |
| 2648 | §1194 | `build_math` | `after_math` | TeXXeT | B | done |
| 2655 | §1194 | `build_math` | `after_math` | TeXXeT | B | done |
| 2662 | §1194 | `build_math` | `after_math` | TeXXeT | B | done |
| 2669 | §1194 | `build_math` | `after_math` | TeXXeT | B | done |
| 2676 | §1199 | `build_math` |  | TeXXeT | B | done |
| 2683 | §1199 | `build_math` |  | TeXXeT | B | done |
| 2690 | §1202 | `build_math` |  | TeXXeT | B | done |
| 2697 | §1203 | `build_math` |  | TeXXeT | B | done |
| 2703 | §1204 | `build_math` |  | TeXXeT | B | done |
| 2709 | §1205 | `build_math` |  | TeXXeT | B | done |
| 2716 | §1206 | `build_math` |  | TeXXeT | B | done |
| 2723 | §1208 | `mode_indep` |  | protected | M | doc only |
| 2732 | §1209 | `mode_indep` |  | protected | M | done (skeleton) |
| 2739 | §1211 | `mode_indep` | `prefixed_command` | tracing | E | done |
| 2746 | §1212 | `mode_indep` |  | protected | M | done (M) |
| 2754 | §1213 | `mode_indep` |  | protected | M | done (M) |
| 2775 | §1213 | `mode_indep` |  | protected | M | doc only |
| 2780 | §1218 | `mode_indep` |  | protected | M | done (M) |
| 2791 | §1221 | `mode_indep` |  | sparse arrays | A | done (skeleton) |
| 2800 | §1224 | `mode_indep` |  | sparse arrays | A | done (skeleton) |
| 2814 | §1225 | `mode_indep` |  | read_line | M | done (M) |
| 2820 | §1225 | `mode_indep` |  | read_line | M | done (M) |
| 2826 | §1226 | `mode_indep` |  | sparse arrays | A | done (skeleton) |
| 2846 | §1226 | `mode_indep` |  | sparse arrays | A | done (skeleton) |
| 2856 | §1226 | `mode_indep` |  | sparse arrays | A | done (skeleton) |
| 2862 | §1227 | `mode_indep` |  | sparse arrays | A | done (skeleton) |
| 2894 | §1236 | `mode_indep` | `do_register_command` | sparse arrays | A | done (skeleton) |
| 2903 | §1236 | `mode_indep` | `do_register_command` | sparse arrays | A | done (skeleton) |
| 2911 | §1237 | `mode_indep` |  | sparse arrays | A | done (skeleton) |
| 2924 | §1237 | `mode_indep` |  | sparse arrays | A | done (skeleton) |
| 2934 | §1238 | `mode_indep` |  | sparse arrays | A | done (skeleton) |
| 2940 | §1239 | `mode_indep` |  | sparse arrays | A | done (skeleton) |
| 2946 | §1240 | `mode_indep` |  | sparse arrays | A | done (skeleton) |
| 2958 | §1241 | `mode_indep` |  | sparse arrays | A | done |
| 2970 | §1246 | `mode_indep` | `alter_integer` | interaction_mode | M | done (M) |
| 2982 | §1247 | `mode_indep` | `alter_box_dimen` | sparse arrays | A | done |
| 2994 | §1248 | `mode_indep` |  | penalties | C | done (skeleton) |
| 3010 | §1248 | `mode_indep` |  | penalties | C | done (skeleton) |
| 3016 | §1257 | `mode_indep` | `new_font` | tracing | E | done |
| 3022 | §1292 | `mode_indep` |  | show_groups | E | done (skeleton) |
| 3029 | §1293 | `mode_indep` | `show_whatever` | show_ifs | E | done |
| 3039 | §1293 | `mode_indep` | `show_whatever` | show_groups | E | done |
| 3046 | §1295 | `mode_indep` |  | protected | M | done (skeleton) |
| 3061 | §1296 | `mode_indep` |  | sparse arrays | A | done |
| 3072 | §1307 | `dump` |  | basic | M | done (skeleton) |
| 3079 | §1308 | `dump` |  | basic | M | done (skeleton) |
| 3086 | §1311 | `dump` |  | sparse arrays | A | done (skeleton) |
| 3093 | §1312 | `dump` |  | sparse arrays | A | done (skeleton) |
| 3101 | §1324 | `dump` |  | hyph_codes | C | done (skeleton) |
| 3108 | §1325 | `dump` |  | hyph_codes | C | done (skeleton) |
| 3115 | §1335 | `main_program` | `final_cleanup` | tracing | E | done |
| 3122 | §1335 | `main_program` | `final_cleanup` | marks, saved_items | A | done |
| 3131 | §1336 | `main_program` | `init_prim` | basic | M | done (skeleton) |
| 3138 | §1337 | `main_program` |  | basic | M | done (skeleton) |
| 3145 | §1337 | `main_program` |  | basic | M | done (skeleton) |
| 3152 | §1362 | `extensions` | `adv_past` | hyph_codes | C | done |
