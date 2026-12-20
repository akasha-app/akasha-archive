# Share choices as one append-only file per computer

Status: Superseded by
[Keep the choices about a document in one file](20261220-keep-the-choices-about-a-document-in-one-file.md)

## Context

A person with several computers lets a service such as iCloud Drive
synchronize the archive directory. Such a service copies whole files and
keeps one version when two computers changed the same file. The choices
about documents were kept in a database inside that directory. Copying a
database in use can damage it, and one computer's choices replaced the
other's.

## Decision

The archive directory holds no database. Each computer appends the
choices made on it to a text file that no other computer writes. Every
computer combines all of these files, and the later choice wins.

What a computer concludes from the files it sees, such as an identity for
a document without one or the removal of a document, can be wrong while
files are still arriving. Such a conclusion yields to a move that a caller
asked for, whichever came later.

## Alternatives considered

- Leave the choices out of the directory. Documents would synchronize,
  but a rejected suggestion would return on every other computer.
- Write the choices into the documents. Archive would change files whose
  prose nobody edited, and two computers could change the same one.
- Run a synchronization of Archive's own. It would need a server or a
  connection between computers that the person already has a service for.

## Consequences

- Any service that copies files can synchronize an archive.
- A choice withdrawn later stays in the file that recorded it.
- Each computer builds its own database and can build it again.
- What only serves one computer, such as answers kept for retries, does
  not reach the others.
