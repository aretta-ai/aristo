// @aristo intent(site = "valid", "The binding rejects overlong inputs.", verify = "neural", id = "ts_length", parent = "rust_length")
const MAX = 255;
export const valid = (n: number) => n <= MAX;
