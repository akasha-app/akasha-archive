# Search and discovery

Readers search the collection by its text and, once a local model is
installed, by its meaning. Archive returns original passages and
references. The caller interprets them.

They also cover the [references](collection.md#read-references) the person
named.

## Search, similar and related

- **Search** starts with words, a question or filters. Readers can
  combine full text with folder, [date and kind](collection.md#date-and-kind),
  topic and tag.
- **Similar** starts with a document, or with one of its passages
  that the caller quotes or names by its heading. It finds other
  documents with similar wording or meaning. No pre-existing link is
  required.
- **Related** starts with a document and shows links to other records,
  backlinks, confirmed relationships, documents sharing a topic or tag,
  and relationships a caller suggested. Unresolved links remain visible.

A text search finds a query of any length that appears verbatim within a
line of a document's prose, in Japanese as in English, ignoring case and
differences between full-width and half-width forms. When no document
contains the whole query, Search returns those that share its words. Each
result says how much of the query its text holds, so that a caller can
tell a document that answers from one that only shares a word.

## Search by meaning

With the model installed, Search and Similar also find passages that say
the same in other words, in English or Japanese, whichever of the two
the query uses. Both kinds of match come in one list, and each result says
which kind found it. A filter applies before the closest passages are
chosen, so it never hides a semantic match that satisfies it. A caller can
restrict a lookup to either kind.

The model runs on the reader's machine. Installing it is the only step
that uses the network. Saving, organizing and finding by text work the
same without it.

The collection has to be embedded once, which takes minutes for thousands
of documents. Embedding can be interrupted and continued. A lookup embeds
a few new or edited passages itself; when more are waiting, it answers
from what is embedded and says that the coverage is partial. A passage
never matches through the meaning of an earlier version of its text or
through another model.

When the model is missing or does not work, an ordinary lookup goes on
with text alone and says so. When a search then finds nothing that holds all
of its words, it also says how to search by meaning, so that nobody takes
a question in other words for one the archive cannot answer. A lookup restricted to semantic matches
reports that it is unavailable instead of substituting text matches.

## Filters

Filters match a document's current classification: explicit
assignments and the writer's, callers' and rules' values nobody rejected.
Readers can restrict a filter to explicit assignments. A rejected tag or
topic never matches.

## What a result shows

Results lead to original records only. A Search result shows the
document's best matching passages, each with its heading and an excerpt,
and says when more passages exist. A Similar result shows the closest
passage. Both say when more results exist.

A reader can always tell a recorded relationship from a candidate:
Related lists links, confirmed relationships, shared topics and tags,
and suggestions separately, and Similar returns only candidates.

## Decide on a candidate

A reader or caller can confirm or reject a candidate that Similar or
Related returns. This records an editorial choice about the pair of the
starting document and the candidate, whichever of them a later lookup
starts from. A Search result has no starting document; relating it to
another document takes a suggestion or a decision that names both. A
rejected pair is never offered again as a suggestion: Related leaves it
out and Similar marks it as rejected. Either document can still be found
on its own.

Looking up candidates never changes the collection's editorial state.
Similarity alone cannot create a backlink, apply a tag or authorize a
move.

## When the index is missing or out of date

Search and Similar tell which sources contributed and when the
collection was last scanned, even for an empty result. Archive rebuilds
a missing index from the records before it answers.

A result whose file changed since it was indexed is marked as changed
rather than quoted as current. A refresh lists the files it cannot read.
One that was indexed before stays in results, marked as changed, and
reading it reports that it is unreadable. Only a
[confirmed removal](editing.md#links-and-removal) takes a record out of
results.

## Local data

Discovery runs on the reader's machine without network access. It needs
no separately running service and no Cortex store. Purging a document
erases what was computed from its text.
