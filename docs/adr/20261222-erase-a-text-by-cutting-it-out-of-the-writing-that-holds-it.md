# Erase a text by cutting it out of the writing that holds it

Status: Accepted

## Context

Sometimes writing that must not be kept ends up in an archive, such as a
password copied into a diary entry. Purging erases whole documents, and only
from the trash; the rest of the entry is still worth keeping. Archive also keeps
copies of what it was sent: the text a revision replaced, proposals and the
answers kept for retries. Akasha asks every component to erase such a text,
naming it once and erasing what was found later, by ID.

## Decision

Archive erases a text by cutting every occurrence of it out of the documents
and trashed documents that hold it. Nothing else in them changes. Archive does
not write words in its place. Copies Archive keeps for itself that hold the
text go whole. An ID names the occurrences in one version of one file, by
position, so it never repeats the text and is no longer valid once the file
changes.

## Alternatives considered

- Erase every document that holds the text. A single password would cost the
  author the rest of the entry, against keeping the writing intact.
- Put a marker such as `[erased]` in place of the text. Archive would then write
  prose into the author's document, which belongs to callers. A caller that
  wants another wording revises the sentence first.
- Name a document in the ID and cut the text again when erasing. The ID would
  have to carry the text, or Archive would have to keep it between the two
  requests.

## Consequences

- A sentence can read oddly after a cut, until someone revises it.
- A document that changed between finding and erasing is not cut. It has to be
  found again.
- Erasing cannot be undone, since nothing of the cut text is kept.
