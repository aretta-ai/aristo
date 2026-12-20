## Dispatch contract

Use `delegate_task({title, task})` when available and authorized. Track its
workerId. Give each worker the absolute project cwd, exact commands, scope,
worker instructions below and evidence format. Tool restrictions are part
of the brief, not an enforced sandbox. No recursive delegation, owner
prompts, source edits, stamp, apply, commits or direct SDK-state writes.
Without delegation work sequentially and disclose the loss of isolation.

Read numeric `pending:` and `claimed:` lines from `--queue-status`. Confirm
the queue belongs to this task before popping; resume existing work rather
than enqueueing it twice. Limit new launches to pending minus launches not
yet claimed. Refill on delivered completions, not by polling workers.
A stranded claim or failed worker is a blocker, not success. Report the
id and final error; never blindly requeue or wait forever.

Workers: empty stdout and exit 0 on pop means drained. Parse task TOML;
serialize real JSON (omit schema comments) as **one argv element**. Use
safe argument passing even for apostrophes. Retry a rejected submission
only for the same task, at most twice. Stop on final failure. Report id,
outcome and the SDK's `accepted: sha256:<hex>`, or final stderr.
Lead: find that report inside any host envelope. Compare the digest with
the exact SDK artifact bytes including trailing newline (filename: replace
`:` with `__`), never a chat copy. Stop on a mismatch. Apply once, only
when workers have finished and pending and claimed are both zero.
