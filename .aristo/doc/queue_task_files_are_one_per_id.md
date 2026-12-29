**Aristo verified intent — `queue_task_files_are_one_per_id`**

Distinct ids get distinct task files, even where the file system ignores case. Lowercase letters, digits and `_` are kept and every other byte is written as `%XX` in uppercase hex; ids never contain `%`, so the mapping is reversible. An id that would spell a Windows device name such as `aux` has its first letter escaped.

<sub>Verify level: **test**</sub>

---
