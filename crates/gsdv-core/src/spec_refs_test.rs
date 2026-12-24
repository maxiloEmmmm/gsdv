use super::*;

/// 协同 task 文件：引言（声明 + 引用）、一个 step（自己的 References）、文件尾 References。
const TASK: &str = "\
意图：upload-retry
任务端与构建端配合 [1][2]，参考 [3]。

```text
意图：in-code-block
[9]
```

## [ ]k3f9aa 本地 step
目标分支：release/3.2
见 [1]。

### References
[1] zettos-task/docs/meta.md

## References
[1] zettos-build#c77e01 — 构建产物写入 task 元数据
[2] zettos-task#k3f9aa（前置：[1]）
[3] zettos-build/docs/artifact.md — 说明（含括号）
[4] https://example.com/rfc
";

/// task 层：只有引言是正文，References 取文件尾，代码块里的声明与 `[n]` 不算。
#[test]
fn parse_task_file_reads_intro_and_tail_references() {
    let refs = parse(TASK, Level::Task);

    assert_eq!(refs.decl(DeclKey::Intent), Some("upload-retry"));
    assert_eq!(refs.decls.len(), 1);
    assert_eq!(refs.cited, [1, 2, 3]);
    assert!(refs.malformed.is_empty());
    assert_eq!(refs.entries.len(), 4);
    let first = &refs.entries[0];
    assert_eq!(first.text, "zettos-build#c77e01");
    assert_eq!(first.note.as_deref(), Some("构建产物写入 task 元数据"));
    assert_eq!(
        first.target,
        Target::Part {
            repo: "zettos-build".into(),
            path: PartPath::StepId("c77e01".into())
        }
    );
    assert_eq!(refs.entries[1].before, [1]);
    assert_eq!(refs.entries[1].note, None);
    assert_eq!(refs.entries[2].note.as_deref(), Some("说明（含括号）"));
    assert!(refs.entries[2].before.is_empty());
    assert!(matches!(refs.entries[3].target, Target::Url(_)));
    assert!(lint(&refs, Level::Task).is_empty());
}

/// step 层：References 是 `### References`，遇到 task 尾部的 `## References` 结束。
#[test]
fn parse_step_stops_at_task_tail() {
    let step = "目标分支：release/3.2\n见 [1]。\n\n### References\n[1] zettos-task/docs/meta.md\n\n## References\n[1] zettos-build#c77e01\n";

    let refs = parse(step, Level::Step);

    // An older `目标分支：` line is no declaration (gsdv owns the target branch).
    assert!(refs.decls.is_empty());
    assert_eq!(refs.entries.len(), 1);
    assert_eq!(refs.entries[0].text, "zettos-task/docs/meta.md");
    assert!(lint(&refs, Level::Step).is_empty());
}

/// 声明行的全角 / 半角冒号都认；值含空格的不是声明。
#[test]
fn parse_decl_accepts_both_colons() {
    let refs = parse(
        "意图:a.b_c-1\n目标分支： main \n意图：two words\n",
        Level::Step,
    );

    assert_eq!(refs.decl(DeclKey::Intent), Some("a.b_c-1"));
    assert_eq!(refs.decls.len(), 1);
}

/// 目标分类：URL、四种部分、路径、相对 / 绝对、认不出。
#[test]
fn classify_covers_every_shape() {
    let part = |text: &str| match classify(text) {
        Target::Part { path, .. } => Some(path),
        _ => None,
    };
    assert_eq!(part("a#p1q2"), Some(PartPath::Project("p1q2".into())));
    assert_eq!(
        part("a#p1q2/t3t4"),
        Some(PartPath::Task("p1q2".into(), "t3t4".into()))
    );
    assert_eq!(
        part("a#p1q2/t3t4/s5s6s7"),
        Some(PartPath::Step(
            "p1q2".into(),
            "t3t4".into(),
            "s5s6s7".into()
        ))
    );
    assert_eq!(part("a#s5s6s7"), Some(PartPath::StepId("s5s6s7".into())));
    assert_eq!(
        classify("a/docs/x.md"),
        Target::Path {
            repo: "a".into(),
            path: "docs/x.md".into()
        }
    );
    assert!(matches!(classify("http://x/y"), Target::Url(_)));
    for relative in ["../a/x.md", "./a/x.md", "/abs/x.md", "a/../b.md"] {
        assert_eq!(classify(relative), Target::Relative, "{relative}");
    }
    for invalid in [
        "a",
        "a#xyz",
        "a#ABCD",
        "x/a#p1q2",
        "#p1q2",
        "a#p1q2/t3t4/s5",
    ] {
        assert_eq!(classify(invalid), Target::Invalid, "{invalid}");
    }
}

/// lint：编号、缺条目、前置、相对路径、认不出、格式错。
#[test]
fn lint_reports_numbering_citations_and_before() {
    let text = "见 [1] 与 [7]。\n## References\n[1] a/x.md（前置：[2]）\n[3] a#p1q2（前置：[1]，[9]）\n[4] ../x.md\n[5] what\nnot an entry\n";

    let errors = lint(&parse(text, Level::Project), Level::Project);

    assert_eq!(
        errors,
        [
            LintError::Malformed(7),
            LintError::BeforeOnNonPart(1),
            LintError::BeforeMissing { no: 1, before: 2 },
            LintError::Numbering {
                expected: 2,
                found: 3
            },
            LintError::BeforeNotPart { no: 3, before: 1 },
            LintError::BeforeMissing { no: 3, before: 9 },
            LintError::Numbering {
                expected: 3,
                found: 4
            },
            LintError::RelativeTarget(4),
            LintError::Numbering {
                expected: 4,
                found: 5
            },
            LintError::InvalidTarget(5, "what".into()),
            LintError::CitedMissing(7),
        ]
    );
}

/// 写错的前置子句整行算格式错。
#[test]
fn malformed_before_clause_is_malformed() {
    let refs = parse("## References\n[1] a#p1q2（前置：1）\n", Level::Task);

    assert_eq!(refs.malformed, [2]);
    assert!(refs.entries.is_empty());
}

/// self first：step 不列部分；仓库 root.md 也不列部分。
#[test]
fn lint_rejects_parts_in_step_and_repo() {
    let step = parse("### References\n[1] a#c77e01\n", Level::Step);
    assert_eq!(lint(&step, Level::Step), [LintError::StepListsPart(1)]);
    assert!(
        LintError::StepListsPart(1)
            .to_string()
            .contains("step 不引用其他部分")
    );

    let repo = parse("## References\n[1] a#p1q2\n", Level::Repo);
    assert_eq!(lint(&repo, Level::Repo), [LintError::RepoListsPart(1)]);
}

/// 声明位置：旧的 `目标分支：` 行在任何层级都不报错；意图字符集；重复。
#[test]
fn lint_checks_declaration_placement() {
    let decl = "目标分支：main\n意图：Upload Retry\n";
    let doc = "目标分支：main\n意图：x\n意图：y\n";

    assert_eq!(
        lint(&parse(doc, Level::Task), Level::Task),
        [LintError::DuplicateDecl(DeclKey::Intent, 3)]
    );
    assert!(
        lint(
            &parse(
                "目标分支：main
",
                Level::Project
            ),
            Level::Project
        )
        .is_empty()
    );
    // 仓库 root.md 的意图是整个仓库的兜底意图（一条意图线一个 M）。
    assert!(
        lint(
            &parse("目标分支：develop\n意图：x\n", Level::Repo),
            Level::Repo
        )
        .is_empty()
    );
    // 值含空格的行不是声明，所以 Upload Retry 被忽略；大写字母触发字符集错误。
    assert!(lint(&parse(decl, Level::Step), Level::Step).is_empty());
    assert_eq!(
        lint(&parse("意图：Upload\n", Level::Step), Level::Step),
        [LintError::IntentCharset("Upload".into())]
    );
}

/// 正文里的链接 `[1](…)`、定义 `[1]:`、行内代码 `` `[2]` `` 和复选框都不算引用。
#[test]
fn citations_skip_links_definitions_and_code() {
    let refs = parse(
        "- [ ] todo\n[1](http://x) `[2]` [3]: def\n真正的 [4]\n",
        Level::Project,
    );

    assert_eq!(refs.cited, [4]);
}

/// 条目是有序列表；旧文档的 `[n]` 写法读出来一样。
#[test]
fn entries_are_an_ordered_list_and_the_old_form_still_reads() {
    let body = "见 [1][2]。\n\n## References\n1. zettos-build#c77e01 — 产物\n2. zettos-task#k3f9aa（前置：[1]）\n";
    let old = body.replace("\n1. ", "\n[1] ").replace("\n2. ", "\n[2] ");

    let refs = parse(body, Level::Task);

    assert!(lint(&refs, Level::Task).is_empty());
    assert_eq!(refs.entries.len(), 2);
    assert_eq!(refs.entries[1].before, [1]);
    assert_eq!(parse(&old, Level::Task).entries, refs.entries);
    assert_eq!(
        parse("## References\n1 a/b.md\n- a/b.md\n", Level::Task).malformed,
        [2, 3]
    );
}
