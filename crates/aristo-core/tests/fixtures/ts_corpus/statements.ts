function scan(queue: number[]) {
  function visit(value: number) {
    if (value < 0) {
      // @aristo intent("Negative values are skipped")
      return;
    }
    for (let i = 0; i < value; i++) {
      // @aristo intent("Each step gets its own sample")
      const sample = next(i);
      emit(sample);
    }
  }

  while (queue.length) {
    // @aristo intent("Consumes the head exactly once")
    visit(queue.shift()!);
  }
  try {
    // @aristo assume("The sink accepts an empty batch")
    commit();
  } catch (error) {
    // @aristo intent("Preserves the original failure")
    throw error;
  }
  switch (state) {
    case "pending":
      // @aristo intent("Pending work is queued for retry")
      retry();
      break;
    default: {
      // @aristo intent("A completed scan returns the number of writes")
      return written;
    }
  }
}

const advance = (cursor: number) => {
  // @aristo assume("The final cursor fits in a safe integer")
  // @aristo intent("Skips one slot", verify = "test")
  // Keep the result unsigned.
  return (cursor + 1) >>> 0;
};
