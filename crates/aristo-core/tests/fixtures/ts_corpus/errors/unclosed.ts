// The diagnostic should point to the first line, not a continuation.

// @aristo intent(
//   "The call to finish() closes the stream",
//   verify = "test"
function finish() {}
