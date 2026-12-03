//! Posting entries to the ledger.

/// The two sides of the ledger. They start equal, at zero.
pub struct Ledger {
    pub debits: i64,
    pub credits: i64,
}

#[aristo::intent("debits equal credits after every post", verify = "neural", id = "ledger_balances")]
pub fn post(ledger: &mut Ledger, amount: i64) {
    ledger.debits += amount;
    ledger.credits += amount;
}

#[aristo::intent("a posted entry is never changed afterwards", id = "entries_are_immutable", parent = "ledger_balances")]
pub fn amend(posted: i64, _requested: i64) -> i64 {
    posted
}

#[aristo::assume("amounts fit in 64 bits", id = "amounts_fit", parent = "ledger_balances")]
pub fn limit() -> i64 {
    i64::MAX
}

#[aristo::intent("rounding is half-even", verify = false, id = "rounding_is_half_even")]
pub fn round(cents: i64) -> i64 {
    let units = cents.div_euclid(100);
    match cents.rem_euclid(100) {
        0..=49 => units,
        50 => units + units.rem_euclid(2),
        _ => units + 1,
    }
}
