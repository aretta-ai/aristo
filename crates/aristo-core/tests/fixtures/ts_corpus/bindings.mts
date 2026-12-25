// @aristo intent("Preserves the concrete key type", verify = false)
export const key = <T extends { key: string }>(item: T) => item.key;

// @aristo intent("Creates a fresh record")
let wrap = <T,>(value: T) => ({ value });

// @aristo intent("Trims both ends")
var clean = function trim(s: string) { return s.trim(); };

// @aristo intent("Waits for the previous write")
export const flush = async () => {
  await pending;
  return true;
};

// @aristo intent("The production flag starts disabled")
export const config = { prod: false } as const satisfies Record<string, boolean>;

// @aristo intent("Starts at the first slot")
let cursor: number = 0;

// @aristo assume("All workers share the same registry")
var registry = new Map();

// @aristo intent("The class expression is local to the binding")
const Token = class Internal { readonly kind = "token"; };
