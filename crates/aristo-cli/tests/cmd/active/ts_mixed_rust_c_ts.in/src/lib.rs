#[aristo::intent(
    "Lengths above 255 are rejected.",
    verify = "neural",
    id = "rust_length"
)]
pub fn valid_length(n: u32) -> bool {
    n <= 255
}
