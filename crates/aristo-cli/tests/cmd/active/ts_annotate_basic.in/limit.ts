// @aristo intent("The limit never drops below one.", verify = "neural", id = "positive_limit")
export function limit(n: number) { return Math.max(n, 1); }
