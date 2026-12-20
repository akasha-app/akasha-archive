# Keep the choices about a document in one file

Status: Accepted. Supersedes
[Share choices as one append-only file per computer](20261219-share-choices-as-one-append-only-file-per-computer.md).

## Context

A service such as iCloud Drive can synchronize the archive directory. Each
computer appended the choices made on it to a file of its own. No file then
said what was decided about a document: that took the past of every computer,
and a computer no longer in use left a file nobody could tell the purpose of.
Documents are files of their own, and what is kept beside them should follow
the same unit.

## Decision

The choices about one document are one text file in the archive directory, to
which every computer appends. A relationship between two documents is kept with
one of them. Every choice carries its time and the later one wins, so the order
and the number of the files do not matter: a second version of a file, which a
service sets aside when two computers changed it apart, is read like the first.

The archive directory holds no database. What a computer concludes from the
files it sees, such as an identity for a document without one or the removal
of a document, yields to a move that a caller asked for, whichever came later,
because files can still be arriving.

## Alternatives considered

- One file for each computer. It never has two versions, but nothing about a
  document can be seen or handled without all of them.
- One file for everything. Any two choices made apart would leave two versions
  of it, however unrelated they are.
- Write the choices into the documents. Archive would change files whose prose
  nobody edited, and a second version of a document would hold up its choices.
- Replace the file with the current state instead of appending. Of two versions
  one would have to be dropped, along with the choices only it holds.

## Consequences

- Two versions of a file lose nothing, but a service that drops one of them
  instead of setting it aside drops the choices in it.
- A choice withdrawn later stays in the file that recorded it.
- An archive has about as many of these files as documents with choices.
- Each computer builds its own database and can build it again.
- What only serves one computer, such as answers kept for retries, does not
  reach the others.
