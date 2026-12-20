// @aristo intent("Negative counts map to zero.", verify = "neural", id = "clamp_count")
export const clamp = (n: number) => Math.max(0, n);
