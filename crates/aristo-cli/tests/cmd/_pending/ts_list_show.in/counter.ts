// @aristo intent("Readers cannot assign a new count.", verify = "neural", id = "readonly_view")
export interface View { readonly value: number }

// @aristo intent("Each step changes the count by one.", verify = "neural", id = "unit_step")
export type Step = -1 | 1;

// @aristo intent("Both directions have a signed step.", verify = "neural", id = "directions")
export enum Direction {
  // @aristo intent("Up increases the count.", verify = "neural", id = "up_step")
  Up = 1,
  Down = -1,
}

// @aristo intent("The initial count is zero.", verify = "neural", id = "initial_count")
export namespace Defaults { export const start = 0; }

// @aristo intent("Resets use the initial count.", verify = "neural", id = "reset_value")
export const RESET = Defaults.start;

// @aristo intent("The count stays nonnegative.", verify = "neural", id = "nonnegative_count")
export class Counter implements View {
  // @aristo intent("New counters start at the reset value.", verify = "neural", id = "new_count")
  value = RESET;

  // @aristo intent("A step cannot take the count below zero.", verify = "neural", id = "bounded_step")
  move(step: Step) { this.value = clamp(this.value + step); }
}

// @aristo intent("Clamping preserves positive counts.", verify = "neural", id = "positive_identity")
export function clamp(n: number) { return Math.max(0, n); }

export function reset(counter: Counter) {
  // @aristo intent("Reset overwrites the previous count.", verify = "neural", id = "overwrite_count")
  counter.value = RESET;
}

// @aristo intent("Direction values cannot be reassigned at runtime.", verify = "neural", id = "freeze_directions")
Object.freeze(Direction);
