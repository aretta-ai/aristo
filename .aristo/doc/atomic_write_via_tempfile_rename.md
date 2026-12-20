**Aristo verified intent — `atomic_write_via_tempfile_rename`**

Each writer exclusively creates its own temporary file in the target directory and renames it over the target only after writing all bytes. Even if a concurrent writer crashes, readers see only the prior state or a complete replacement, never a partial file. A target whose name ends in `.tmp`, ignoring case and trailing dots or spaces, is refused before anything is created, so no target can alias a staging file on a case-insensitive or Windows file system.

<sub>Verify level: **neural**</sub>

---
