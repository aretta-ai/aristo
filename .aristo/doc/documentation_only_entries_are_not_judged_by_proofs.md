**Aristo verified intent — `documentation_only_entries_are_not_judged_by_proofs`**

A documentation-only entry (an assume, or an intent with `verify = false`) is never given a status from a proof, in either pass. A proof it kept from when it was checkable stays on disk and counts again, unchanged, once the entry is checkable. Judging it meanwhile would mark a claim that asks for no check as Stale.

<sub>Verify level: **test**</sub>

---
