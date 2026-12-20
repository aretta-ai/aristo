**Aristo verified intent — `queue_ignores_non_task_files`**

Only `<name>.toml` files whose name doesn't start with `.` are tasks. Atomic-write staging files and other stray files in a queue directory are never claimed, reaped or counted, so a pop cannot move a writer's staging file.

<sub>Verify level: **test**</sub>

---
