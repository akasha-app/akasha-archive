# Let a merged document answer for its sources

Status: Accepted

## Context

When two documents become one, others still hold a reference to the one that
went away, such as a Cortex memory naming its source. Archive cannot find or
correct those references.

## Decision

The reference of a document merged into another leads to the one that holds
its text. A restored document answers to its own reference again.

## Alternatives considered

- Report the old reference as removed. Every holder would lose its way to
  text that still exists.
- Leave a short file behind that points to the merged document. It would
  turn up in folders and searches as writing nobody wrote.

## Consequences

- A caller that follows an old reference learns the current one from the
  answer.
- Archive remembers where a merged document went even after its file is
  erased.
