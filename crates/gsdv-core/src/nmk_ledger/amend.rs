//! Amendments: the user's words voided the expected result of some cases of a change, so it
//! starts a new plan; its M reads it on the change, so does its K.
use super::{Ledger, LedgerError, MailKind, require_text};

impl Ledger {
    /// Record an amendment of an open change and mail it on the change; what it delivered for
    /// the old plan is out of play (pending round superseded, run of tests gone); returns (new
    /// plan, mail seq). Example: ("c34", "n1", "作废：实测 导出\n导出改成 CSV", at) on plan 0 ->
    /// (1, 9); a cancelled change -> Err(ChangeClosed); one landing -> Err(ChangeAccepted).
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
        if change.accepted() {
            return Err(LedgerError::ChangeAccepted(id.to_owned()));
        }
        change.withdraw();
        // They failed against expectations that no longer hold.
        change.verify_failures.clear();
        change.amendments.push(text.to_owned());
        let plan = change.plan_round();
        let m = change.m.clone();
        let mail = format!(
            "amend {id} plan {plan} from {by}\n{text}\n这些 case 之前 plan 的工作作废，按新 plan 重做。"
        );
        let seq = self.append_mail(&m, Some(id), MailKind::Amended, &mail, at)?;
        Ok((plan, seq))
    }
}
