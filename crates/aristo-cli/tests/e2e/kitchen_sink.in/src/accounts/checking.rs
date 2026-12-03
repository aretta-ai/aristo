#[aristo::intent("the balance never goes below zero", verify = "neural")]
pub fn withdraw(balance: i64, amount: i64) -> i64 {
    if amount > balance {
        balance
    } else {
        balance - amount
    }
}
