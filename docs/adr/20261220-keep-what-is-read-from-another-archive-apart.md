# Keep what is read from another archive apart

Status: Accepted

## Context

A person can have several secretaries, such as one at home and one at work.
The one at work should find what the one at home filed. What it files at work
must never travel back, and what it reads must not become its own. Opening an
archive also writes to it: it notes identities and removals, generates pages
and repairs links.

## Decision

Archive reads the archive of another record without writing anything there.
What it needs to search it, such as an index, it keeps below its own data, apart for
each archive. Own documents and those of other records meet only in an answer.

## Alternatives considered

- Open the other archive like the own one. Looking something up at work would
  then change the folder at home, and would fail where the folder may only be
  read.
- Copy the documents into the own archive. The copies would go stale, and a
  document erased in the other archive would live on in this one.
- Keep one index for all archives and mark where each document came from. Two
  archives can use the same reference, and everything that files, moves or
  purges would have to leave the marked documents out.

## Consequences

- An archive that is no longer read is gone once its index is deleted.
- No relationship can be recorded between documents of two records.
- What was computed from a document exists twice, so a removal in the other
  archive takes effect here only after Archive has read it.
