**Aristo verified intent — `atomic_write_via_tempfile_rename`**

Each writer exclusively creates its own temporary file in the target directory and renames it over the target only after writing all bytes. Even if a concurrent writer crashes, readers see only the prior state or a complete replacement, never a partial file. Targets ending in `.tmp` (ignoring case and trailing dots or spaces) are refused. A path that the file system resolves to a staging file some other way (ignorable characters, streams, links) is out of scope.

<sub>Verify level: **neural**</sub>

---
