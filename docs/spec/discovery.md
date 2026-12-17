# Search and discovery

Status: Proposed

Readers can always search the collection without a model. Enabling
local embeddings adds semantic matches. Archive returns original
passages and references. The caller interprets them.

## Search, similar and related

- **Search** starts with words, a question or filters. Readers can
  combine full text with folder, [date and kind](collection.md#date-and-kind),
  topic and tag. Hybrid search combines text and semantic matches into
  one result list. Readers can restrict a lookup to text matches or to
  semantic matches.
- **Similar** starts with a document, or with one of its passages
  that the caller quotes or names by its heading. It finds other documents with similar
  wording or, when available, meaning. No pre-existing link is required.
- **Related** starts with a document and shows outgoing links,
  backlinks, confirmed relationships, shared topics and tags, and
  suggested neighbors. Suggested neighbors come from rules and, when
  embeddings are available, from semantic matches. Unresolved links
  remain visible.

A text search finds any query that appears verbatim in a document,
in Japanese prose as in English, ignoring differences between
full-width and half-width forms.

Filters match a document's current classification: explicit
assignments and inferred ones nobody rejected. Readers can restrict a
filter to explicit assignments. A rejected tag or topic never matches.
A selective filter does not hide semantic matches that satisfy it.

## What a result shows

Results lead to original records only. Generated browse pages are not
results. A result shows the document's best matching passages, each
with its heading or location and an excerpt. It says when more passages
or more results exist.

Each result gives its reasons with their source, using the same
distinctions as [filing](collection.md): an explicit decision, a rule
match, a caller suggestion, a text match or a semantic match. A reader
can always tell a recorded relationship from a candidate.

## Decide on a candidate

A reader or caller can confirm or reject a candidate that Similar or
Related returns. This records an editorial choice about the pair of the
starting document and the candidate, whichever of them a later lookup
starts from. A Search result has no starting document; relating it to
another document takes a suggestion or a decision that names both. A rejected pair is never
offered again as a suggestion: Related leaves it out and Similar marks
it as rejected. Either document can still be found on its own.

Looking up candidates never changes the collection's editorial state.
Semantic candidates exist only for the lookup that produced them.
Archive does not store them as inferred tags or related documents, so
organizing gives the same results with or without embeddings.
Similarity alone cannot create a backlink, apply a tag or authorize a
move. Confirmed relationships survive loss of semantic search.

## When an index is missing or out of date

Callers can tell which sources contributed, when the collection was
last scanned and whether coverage is partial. This information is
available even for an empty result. A normal lookup continues with
available sources when embeddings are disabled, missing or unusable,
or while any index is rebuilt. A lookup restricted to semantic matches
reports unavailability instead of silently substituting text matches.

A result whose file changed since it was indexed is marked as changed
rather than quoted as current. An unreadable file stays visible as
unreadable. Only a [confirmed removal](editing.md#links-and-removal)
takes a record out of results. After refresh, an edited section cannot
match through its obsolete vector. Coverage stays visibly partial until
the current collection is indexed.

## Local data and recovery

Embedding documents and queries runs on the reader's machine without
network access. Discovery needs no separately running service, and no
Cortex store. Saving a document does not depend on embedding success.

Readers can discard the vector index and rebuild it from the records.
Semantic matches come only from vectors produced by the configured
model. After a model change, coverage is partial until the collection
is embedded again. Changing models may change the matches. Neither
rebuilding nor switching models changes the originals, their paths or
editorial decisions.
