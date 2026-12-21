//! Amendments: the user's words voided the expected result of some cases of a change, so it
//! starts a new plan (plan N = N amendments); its M reads it on the change, so does its K.
use super::{Ledger, LedgerError, MailKind, require_text};

impl Ledger {
    /// The plan a change works to now: one more per amendment, e.g. c34 with 2 amendments -> 2.
    pub fn plan_of(&self, id: &str) -> Option<u64> {
        self.changes
            .get(id)
            .map(|change| change.amendments.len() as u64)
    }

    /// Record an amendment of an open change and mail it on the change; returns (new plan,
    /// mail seq). Example: ("c34", "n1", "作废：实测 导出\n导出改成 CSV", at) on plan 0 -> (1, 9);
    /// a cancelled change -> Err(ChangeClosed).
    pub fn amend_change(
        &mut self,
        id: &str,
        by: &str,
        text: &str,
        at: u64,
    ) -> Result<(u64, u64), LedgerError> {
        require_text(text)?;
        let change = self
            .changes
            .get_mut(id)
            .ok_or_else(|| LedgerError::UnknownChange(id.to_owned()))?;
        if !change.is_open() {
            return Err(LedgerError::ChangeClosed(id.to_owned()));
        }
        change.amendments.push(text.to_owned());
        let plan = change.amendments.len() as u64;
        let m = change.m.clone();
        let mail = format!(
            "amend {id} plan {plan} from {by}\n{text}\n这些 case 之前 plan 的工作作废，按新 plan 重做。"
        );
        let seq = self.append_mail(&m, Some(id), MailKind::Amended, &mail, at)?;
        Ok((plan, seq))
    }
}
