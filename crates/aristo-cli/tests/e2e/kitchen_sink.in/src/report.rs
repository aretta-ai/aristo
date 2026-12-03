#[aristo::intent("the report lists every account once", verify = "neural", id = "report_lists_accounts")]
pub fn report(accounts: &[u32]) -> Vec<u32> {
    let mut listed = accounts.to_vec();
    listed.sort_unstable();
    listed.dedup();
    listed
}
