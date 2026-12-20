**Aristo verified intent — `backlog_writes_are_atomic_via_tempfile_rename`**

Backlog writes go through `atomic_write` (temp-file + rename) so a concurrent reader cannot observe a partially-serialized file. Every later read of a kind's deferred items (status counts, appends, drains) parses this file, and a partial file could make those reads fail or silently lose user-deferred items — the failure mode the substrate exists to prevent.

<sub>Verify level: **neural**</sub>

---
