//! The lines of an NS's 文档 tab: its unfinished document tree, folded until unfolded, and under a
//! repository or project the files of its `docs/` folder. A file has no state and no M: a click
//! shows it.
use super::{NmkView, NsView};
use crate::nmk_model::NmkFolds;
use crate::workflow_docs::DOCS_DIR;
use std::path::PathBuf;

/// What a line of the 文档 tab stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocKind {
    /// A document of the tree, by its row in [`NmkView::tree`].
    Node(usize),
    /// The `docs/` folder of the document above.
    Folder,
    /// A file in it, by its path (joinable with the workspace path).
    File(PathBuf),
}

/// One line of the 文档 tab, e.g. {title: "docs", depth: 1, fold: Some(false), key: "shop docs",
/// kind: Folder}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocLine {
    /// A document's title, "docs", or a file's path in its folder.
    pub title: String,
    /// Indent level.
    pub depth: usize,
    /// Some(open) when lines fold under it.
    pub fold: Option<bool>,
    /// Its fold key: a document's spec ID; a folder's has a space, which no spec ID has.
    pub key: String,
    /// What it stands for.
    pub kind: DocKind,
}

impl NmkView {
    /// The lines of `ns`'s 文档 tab as the user folded it. Example: shop with a file docs/a.md and
    /// 导出 to do, "shop" and "shop docs" opened -> ["shop" (open), "docs" (open), "a.md", "导出"].
    pub fn doc_lines(&self, ns: &NsView, folds: &NmkFolds) -> Vec<DocLine> {
        self.doc_lines_open(ns, |key| folds.document_open(key))
    }

    /// Every line of `ns`'s 文档 tab, for a front end that folds them itself.
    pub fn doc_lines_all(&self, ns: &NsView) -> Vec<DocLine> {
        self.doc_lines_open(ns, |_| true)
    }

    /// The lines with the folds `open` accepts. Example: |_| false -> the repositories.
    fn doc_lines_open(&self, ns: &NsView, open: impl Fn(&str) -> bool) -> Vec<DocLine> {
        let mut lines = Vec::new();
        let rows = self.fold_rows(
            &ns.tree_shown,
            |at| open(&self.tree[at].node),
            |at| self.has_files(at),
        );
        for (at, fold) in rows {
            let row = &self.tree[at];
            lines.push(DocLine {
                title: row.title.clone(),
                depth: row.depth,
                fold,
                key: row.node.clone(),
                kind: DocKind::Node(at),
            });
            if fold == Some(true) {
                lines.extend(self.folder_lines(at, &open));
            }
        }
        lines
    }

    /// Whether row `at` of the tree has a `docs/` folder to list (a `↗` row never does).
    pub(super) fn has_files(&self, at: usize) -> bool {
        !self.tree[at].reference && !self.tree[at].docs.is_empty()
    }

    /// The `docs/` folder right under row `at` of the tree, with its files when `open` accepts its
    /// key; nothing without files. Example: project 导出订单 with a.md, folded -> ["docs" (closed)].
    pub(super) fn folder_lines(&self, at: usize, open: impl Fn(&str) -> bool) -> Vec<DocLine> {
        if !self.has_files(at) {
            return Vec::new();
        }
        let row = &self.tree[at];
        let key = format!("{} {DOCS_DIR}", row.node);
        let shown = open(&key);
        let files = row.docs.iter().filter(|_| shown).map(|file| DocLine {
            title: file.name.clone(),
            depth: row.depth + 2,
            fold: None,
            key: format!("{key}/{}", file.name),
            kind: DocKind::File(file.path.clone()),
        });
        let folder = DocLine {
            title: DOCS_DIR.to_owned(),
            depth: row.depth + 1,
            fold: Some(shown),
            key: key.clone(),
            kind: DocKind::Folder,
        };
        std::iter::once(folder).chain(files).collect()
    }
}
