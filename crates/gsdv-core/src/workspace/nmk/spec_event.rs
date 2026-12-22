//! What the background jobs of the document commands (spec writes, the
//! user's saves, amend, branch) hand back to
//! the drain, as one [`RuntimeEvent::Spec`] variant.
use super::*;

/// One finished background job of a document command, e.g. a spec commit of n1.
pub enum SpecEvent {
    /// A spec write finished (committed, unchanged or refused).
    Committed(Box<super::spec::SpecCommitted>),
    /// The user's save of a document from the NMK view ended.
    DocSaved(super::doc_save::DocSaved),
    /// The git check of a loaded head against a held reply's commit finished.
    LoadChecked(super::load_check::LoadChecked),
    /// The cases an `amend` names were read.
    AmendChecked(Box<super::amend::AmendChecked>),
    /// The steps a command is about got their case IDs.
    CasesNumbered(Box<super::case_ids::CasesNumbered>),
    /// The branch a `branch` command sets was looked up (or created).
    BranchChecked(Box<super::branch::BranchChecked>),
}

impl WorkspaceRuntime {
    /// Apply one finished job in the drain. Example: Committed for n1's add-step -> the reply
    /// waits for the load that has the commit.
    pub(super) fn nmk_spec_event(&mut self, event: SpecEvent) {
        match event {
            SpecEvent::Committed(done) => self.nmk_spec_committed(*done),
            SpecEvent::DocSaved(saved) => self.nmk_doc_saved(saved),
            SpecEvent::LoadChecked(checked) => self.nmk_spec_reply_checked(checked),
            SpecEvent::AmendChecked(checked) => self.nmk_amend_checked(*checked),
            SpecEvent::CasesNumbered(done) => self.nmk_cases_numbered(*done),
            SpecEvent::BranchChecked(checked) => self.nmk_branch_checked(*checked),
        }
    }
}
