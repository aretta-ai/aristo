pub fn settle(debit: i64, credit: i64) -> i64 {
    aristo::intent_stmt!("the fee is added exactly once", verify = "neural", id = "fee_added_once");
    let total = debit + credit + 2;
    total
}

pub fn close() {
    let open = 0;
    let _ = open;
    aristo::intent_stmt!("no entry is open when the period closes", id = "period_is_closed");
}

#[aristo::intent("a closed period accepts no new entry", id = "closed_period_is_final", parent = "period_closes")]
pub fn reject() {}
