# Set removed documents aside until their owner purges them

Status: Accepted

## Context

People remove documents they no longer want, and assistants remove them on
their behalf. Archive keeps no history of a file. Erasing one on the first
request could cost the author writing that nothing can bring back.

## Decision

Removing a document moves its file to a trash inside the archive directory,
from where it can return as the same document. Only a separate request that
names the document erases it. Archive never erases one by itself.

## Alternatives considered

- Erase the file and rely on the reader's backups. Many folders have none,
  and a backup does not bring back the choices made about the document.
- Use the trash of the operating system. Each system has its own, some have
  none, and a document in it can no longer be named by its reference.
- Erase what has been in the trash for some time. An author who returns
  months later would lose writing nobody decided to lose.

## Consequences

- A wrong removal is undone with the document's reference and choices intact.
- The trash is shared with every computer that shares the archive.
- The trash grows until its owner purges it.
