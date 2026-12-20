export type Count = number;

// @aristo intent("Counts cannot decrease.", verfiy = "neural")
export const next = (n: Count) => n + 1;
