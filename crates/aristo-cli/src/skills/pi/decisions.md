## Decisions in Pi

Show the entire card or diff in chat first. On Shipyard, if available, use
`ask_user({question, options})` (Needs), one question at a time. Name the
item, consequence and distinct choices; ask separately for any free text.
On plain Pi ask in chat and wait. A dismissal, ambiguous answer, failed tool
or worker report is not consent. Leave unresolved items pending. Workers
without permission to ask report open decisions to their lead.

Run `aristo session active` first. Inspect `aristo session status` for the
kind and scope. Resume the same review without redispatching, or pause on
an unrelated one. The extension's hints are advisory. Never silently close
a session, bypass a guard or hand-edit SDK state. After triage use
`aristo session exit`, or `aristo session exit --defer-undecided` on an
explicit early stop. Defer blocked mutations until then; revalidate first.
