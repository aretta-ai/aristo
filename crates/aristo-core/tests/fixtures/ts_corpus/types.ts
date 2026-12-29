// @aristo intent("The payload is read-only")
export interface Frame<T> {
  readonly payload: T;
}

// @aristo intent("Extracts just the payload type")
type Payload<F> = F extends Frame<infer T> ? T : never;

// @aristo intent("Wire values remain stable")
export enum Code { Ack = 1, Retry = 2 }

// @aristo intent("Options are bit flags")
const enum Flags { Read = 1, Write = 2 }

enum Direction {
  // @aristo intent("North is the default")
  North,
  // @aristo intent("South has a reserved value")
  South = 10,
}

const enum Bits {
  // @aristo intent("The high flag occupies the sign bit")
  High = 1 << 31,
}

// @aristo intent("Only versioned helpers are public")
export namespace Protocol {
  export const version = 1;
}

// @aristo assume("The host installs the codec")
module Legacy { export type Codec = string; }
