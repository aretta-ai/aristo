**Aristo verified intent — `atomic_write_via_tempfile_rename`**

Each writer exclusively creates its own temporary file in the target directory and renames it over the target only after writing all bytes. Even if a concurrent writer crashes, readers see only the prior state or a complete replacement, never a partial file.

<sub>Verify level: **neural**</sub>

---
