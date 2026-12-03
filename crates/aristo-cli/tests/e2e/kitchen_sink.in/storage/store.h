#ifndef LEDGER_STORE_H
#define LEDGER_STORE_H

// @aristo assume("the caller holds the store lock", id = "caller_holds_lock")
struct Store { int fd; };

#endif
