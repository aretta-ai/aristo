// @aristo assume("The host returns a monotonic tick")
declare function tick(): number;

// @aristo assume("The package provides a reader")
declare module "x" {
  export function read(): string;
}

// @aristo assume("The payload is always text")
declare namespace Host {
  function load(): string;
}
