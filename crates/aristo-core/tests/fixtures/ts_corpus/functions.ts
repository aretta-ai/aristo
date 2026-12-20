// @aristo intent(site = "finish", "Closes the stream", id = "stream_closed")
// @aristo assume("The input is already decoded", id = "decoded")
// @aristo intent(
//    "The prefix ends before the first ')' or spans
//       the entire decoded input",
//    verify = "neural",
//    parent = ["decoded", "stream_closed"],
//    id = "prefix_excludes_delimiter",
// )
/**
 * Read one chunk. Call finish() after the last chunk.
 */
export async function prefix(input: string) {
  return input.split(")")[0];
}

// @aristo intent("Returns the first value regardless of representation", verify = "test")
export function first(xs: string): string;
export function first<T>(xs: T[]): T;
export function first(xs: string | unknown[]) { return xs[0]; }

// @aristo intent("Visits each token once", verify = true)
function* tokens(input: string) { yield* input; }

// @aristo intent("Reads chunks lazily", parent = "decoded")
export async function* chunks(source: AsyncIterable<string>) {
  for await (const part of source) yield part;
}

function finish() { stream.close(); }

// @aristo assume(site = "tokens", "The stream contains no surrogate pairs")
