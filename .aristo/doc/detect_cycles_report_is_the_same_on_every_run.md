**Aristo verified intent — `detect_cycles_report_is_the_same_on_every_run`**

The search starts from the ids in ascending order and follows each id's parents in the order they were written, so the same graph gives the same cycle on every run. The graph is an ordered map for that reason: starting from a hash map's iteration order would make the report differ between runs of one command on one tree.

<sub>Verify level: **test**</sub>

---
