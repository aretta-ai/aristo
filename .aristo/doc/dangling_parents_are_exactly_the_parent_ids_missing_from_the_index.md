**Aristo verified intent — `dangling_parents_are_exactly_the_parent_ids_missing_from_the_index`**

A parent id is dangling exactly when it is not a key of this index. Every such pair is returned, one per missing parent, and a parent that is present is never returned. The order follows the ordered entry map, so two runs over one index list the same pairs in the same order.

<sub>Verify level: **test**</sub>

---
