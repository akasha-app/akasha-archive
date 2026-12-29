# Import copies and leave the folder alone

Status: Accepted

## Context

People come to Archive with writing they kept elsewhere. Archive writes an
identity into each document it files and later moves, revises and removes it.
The folder the writing comes from often still belongs to another program, or
is the only other place where the writing exists.

## Decision

Importing a folder files copies of its documents. The folder is only read, and
nothing ties the copies to it afterwards.

## Alternatives considered

- Move the files into the archive. A mistaken import would take a folder apart
  that another program still uses.
- Adopt the folder where it is. Archive would then write identities and moves
  into files of another program, and an archive would no longer be one
  directory that can be copied.
- Keep the copies in step with the folder. An edit on either side would need
  an authoritative one, which each document already has in the archive.

## Consequences

- The person decides what becomes of the original folder.
- An edit in the folder after the import does not reach the archive.
