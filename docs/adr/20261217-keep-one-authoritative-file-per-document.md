# Keep one authoritative file per document

Status: Proposed

## Context

People edit documents directly while assistants find them through
several overlapping categories. A reader can encounter the same entry
in a diary, a topic listing and a search result.

## Decision

One ordinary, human-readable file holds the authoritative text of each
document. Every view leads back to that file.

## Alternatives considered

- Export files from a database. An edit to an export could disappear
  when the next export replaces it.
- Maintain an editable copy under every category. Two readers could
  correct different copies without knowing they had diverged.

## Consequences

Readers can recover the text without Archive. Archive must account for
changes made while it was absent. Rebuilding a view cannot restore a
lost original.
