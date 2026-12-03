#[aristo::intent("every entry has an owner", id = "entry_has_owner")]
pub fn owner(claimed_by: Option<u32>) -> u32 {
    // An entry nobody claimed belongs to the house account, 0.
    claimed_by.unwrap_or(0)
}

pub fn reconcile(first: &[i64], second: &[i64]) -> bool {
    aristo::intent_stmt!("each batch is reconciled before the next starts");
    let first_balances = first.iter().sum::<i64>() == 0;
    aristo::intent_stmt!("each batch is reconciled before the next starts");
    let second_balances = second.iter().sum::<i64>() == 0;
    first_balances && second_balances
}
