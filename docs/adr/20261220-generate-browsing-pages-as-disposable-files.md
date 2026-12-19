# Generate browsing pages as disposable files

Status: Accepted

## Context

Each document has one place in the archive, so a topic's folder misses
the diary entries that belong to the topic. Someone who reads the archive
with an ordinary Markdown reader, without the command, has no way to see
them together.

## Decision

Archive writes lists of links, one per topic and tag, as files in the
archive. They are derived from the collection, never documents of it, and
Archive can replace or delete them at any time unless a person edited them.

## Alternatives considered

- Answer the question only through the command. A person reading in another
  program never sees the answer.
- Put links or copies of the documents in folders per topic. Symbolic
  links do not survive every synchronizing service, and copies would be
  edited apart.

## Consequences

- A list is as old as the last time it was generated.
- Searches of the folder by other programs also find the lists.
- Archive must recognize its own lists, so that they never become
  documents.
