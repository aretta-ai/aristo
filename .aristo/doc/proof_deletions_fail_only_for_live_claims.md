**Aristo verified intent — `proof_deletions_fail_only_for_live_claims`**

A tracked proof missing from disk is a regression only if its claim still exists and could still use it. Removing a claim and its proof together is informational, and so is removing a verified proof whose claim no longer requests the proof's method. A counterexample or an unreadable proof is never retired that way.

<sub>Verify level: **test**</sub>

---
