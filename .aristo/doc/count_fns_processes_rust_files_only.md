**Aristo verified intent — `count_fns_processes_rust_files_only`**

Only Rust files reach the Rust parser. TypeScript and JavaScript count implementations, never signatures or test files; parse errors elsewhere in the file do not invalidate that count. C sources and headers contribute definitions, not prototypes.

<sub>Verify level: **test**</sub>

---
