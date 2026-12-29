// @aristo intent("Registration occurs when the class is evaluated", id = "register_once")
/** Handler base class. */
@catalogue("primary")
export abstract class Handler {
  static { register(this); }
  abstract apply(): void;
}

abstract class Counter {
  // @aristo intent("The counter never moves backwards")
  abstract advance(by: number): void;

  // @aristo intent("Each counter starts at zero")
  #count = 0;

  // @aristo assume("The name is supplied by the caller")
  readonly name: string;

  // @aristo intent("Stores the supplied name")
  constructor(@inject("name") name: string) { this.name = name; }

  // @aristo intent("Reads the latest count")
  get count() { return this.#count; }
  // @aristo intent("Rejects negative counts")
  set count(next: number) { this.#count = Math.max(0, next); }

  // @aristo intent("Only the instance can reset itself")
  #reset() { this.#count = 0; }

  // @aristo intent("A fresh series starts at one")
  static first() { return 1; }

  // @aristo intent("Updates in one step")
  /** Accepts a signed increment. */
  @trace()
  @audit
  add(@positive by: number) { this.#count += by; }

  // @aristo intent("The callback retains this instance")
  snapshot = () => this.#count;

  // @aristo intent("Formats the supplied value in decimal")
  static format = function (n: number) { return n.toString(10); };

  clear() {
    // @aristo intent("Clearing reuses the private reset")
    this.#reset();
  }
}

// @aristo intent("A new accumulator has no entries")
class Accumulator { entries: number[] = []; }
