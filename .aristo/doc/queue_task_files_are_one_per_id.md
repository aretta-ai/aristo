**Aristo verified intent — `queue_task_files_are_one_per_id`**

Distinct ids get distinct task files. `:` is illegal in filenames on some hosts, so it is written as `%3A`; ids never contain `%`, so the mapping is reversible. A local id such as `kanon__zero` cannot touch the task for `kanon:zero`.

<sub>Verify level: **test**</sub>

---
