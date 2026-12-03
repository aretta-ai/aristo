/// What is owed: the amount, and a fee of 2.
pub fn settle(amount: i64) -> i64 {
    aristo::intent_stmt!("the fee is added exactly once", verify = "neural", id = "fee_added_once");
    let total = amount + 2;
    total
}

pub fn close(open_entries: usize) {
    assert!(open_entries == 0);
    aristo::intent_stmt!("no entry is open when the period closes", id = "period_is_closed");
}

#[aristo::intent("a closed period accepts no new entry", id = "closed_period_is_final", parent = "period_closes")]
pub fn accepts(period_is_closed: bool) -> bool {
    !period_is_closed
}
