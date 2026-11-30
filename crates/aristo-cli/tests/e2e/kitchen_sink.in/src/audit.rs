#[aristo::intent("every entry has an owner", id = "entry_has_owner")]
pub fn owner() {}

pub fn reconcile() {
    aristo::intent_stmt!("each batch is reconciled before the next starts");
    let first = 1;
    aristo::intent_stmt!("each batch is reconciled before the next starts");
    let second = 2;
    let _ = first + second;
}
