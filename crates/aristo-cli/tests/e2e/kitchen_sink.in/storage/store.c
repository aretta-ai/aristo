#include <stdio.h>

// @aristo intent("a write is flushed before it is acknowledged", id = "write_is_flushed")
int store_write(FILE *log, const char *entry) {
    if (fputs(entry, log) == EOF || fflush(log) != 0) {
        return -1;
    }
    return 0;
}

// @aristo intent("an entry is written once", id = "entry_has_owner")
int store_append(FILE *log, const char *entry, int already_written) {
    return already_written ? 0 : store_write(log, entry);
}
