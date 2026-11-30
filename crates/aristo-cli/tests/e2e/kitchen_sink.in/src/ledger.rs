//! Posting entries to the ledger.

#[aristo::intent("debits equal credits after every post", verify = "neural", id = "ledger_balances")]
pub fn post(debit: i64, credit: i64) -> i64 {
    debit - credit
}

#[aristo::intent("a posted entry is never changed afterwards", id = "entries_are_immutable", parent = "ledger_balances")]
pub fn amend() {}

#[aristo::assume("amounts fit in 64 bits", id = "amounts_fit", parent = "ledger_balances")]
pub fn limit() -> i64 {
    i64::MAX
}

#[aristo::intent("rounding is half-even", verify = false, id = "rounding_is_half_even")]
pub fn round(amount: i64) -> i64 {
    amount
}
