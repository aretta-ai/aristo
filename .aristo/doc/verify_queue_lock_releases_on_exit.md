**Aristo verified intent — `verify_queue_lock_releases_on_exit`**

The verify queue lock is an OS file lock held as long as the returned guard. The OS releases it when the process exits, even after Ctrl-C or a crash, so an interrupted command never leaves the queue locked. A command that finds the lock held waits for the holder instead of giving up after a fixed time.

<sub>Verify level: **test**</sub>

---
