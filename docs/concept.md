# Concept

Akasha Archive keeps finished writing readable and easy to find.

## What belongs here

A guide, a memo and a diary entry can describe the same evening. Each
deserves its own title, wording and context. A reader looking for the
decision to cancel an event should be able to open the original note,
even if a later guide recommends a different course of action.

“Finished” means ready to keep and read. A guide can still evolve.
A diary entry can still contain mistakes worth correcting.

## Who uses it

An AI assistant often writes and organizes the records. A person might
open the folder months later, correct a paragraph in an editor and
follow a link to the account of that evening. Both should find the same
documents. Neither should need to understand the entire filing system
to contribute one.

## Principles

- **Keep the writing intact.** A classification mistake should be cheap
  to undo. It should never cost the author a sentence.
- **File once, find from several directions.** Choose a sensible home
  for each document. Make date, topic, kind and links independent ways in.
- **Save first.** An uncertain topic or an unavailable organizer should
  never prevent capture.
- **Keep familiar paths useful.** Place new writing automatically.
  Once filed, suggest moves and let the owner decide.
- **Respect corrections.** A person who fixes a tag once should see the
  correction survive the next organizing pass.

## Boundaries

People, scripts and assistants use the same tools to look up topics,
suggest connections and correct classifications. Archive applies local
rules even when nobody supplies hints.

Writing and interpreting prose belong to callers. An optional local
embedding model helps find passages expressed in different words. A close match gives the reader something to inspect. It cannot
decide where a document belongs or what its author meant.

Senses handles incoming material. Cortex supports agent recall. Archive
keeps the document someone chose to preserve. An assistant records what
it learned in Cortex and saves finished writing in Archive. Cortex may
remember what a record says and where it lives, but the record in
Archive remains the text to read and correct. Reading it should require
neither component, a running service nor an Archive command.

A person can have several secretaries, each with an archive of its own.
One of them can be allowed to
[read the archive](spec/collection.md#read-the-archive-of-another-secretary)
of another. It can never change it, and nothing it files goes back.

Archive does not decide which observations deserve publication, silently
revise an account in light of new evidence, or require the author to
maintain a taxonomy.
