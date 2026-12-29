**Aristo verified intent — `walk_excludes_normalize_to_forward_slash`**

Before glob matching, the walker joins relative path components with `/`. The same forward-slash exclude list in aristo.toml matches the same component sequence on POSIX and Windows, even when separators between components are repeated.

<sub>Verify level: **neural**</sub>

---
