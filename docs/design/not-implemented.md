# Not implemented yet

What Archive is meant to do and the command does not do today. The
[specification](../spec/README.md) describes only what works. When one of
these is built, its promises move there. The reasons and open choices are
in the [design review](questions.md).

## Semantic search

Optional local embeddings would let Search and Similar find passages
phrased differently from the query. Decided in
[make vector search optional and local](../adr/20261217-make-vector-search-optional-and-local.md),
but no model has been evaluated or selected. Today a lookup restricted to
semantic matches fails and every other lookup uses text alone.

It should keep these promises:

- Embedding documents and queries runs on the reader's machine without
  network access. Saving never depends on it.
- Hybrid search combines text and semantic matches into one list. A
  selective filter does not hide semantic matches that satisfy it.
- A normal lookup continues with text while embeddings are disabled,
  missing, unusable or being rebuilt, and says that coverage is partial.
- Semantic matches come only from vectors the configured model produced.
  After a refresh, an edited section cannot match through its obsolete
  vector.
- Semantic candidates exist only for the lookup that produced them, so
  organizing gives the same results with or without embeddings.
- Discarding vectors or changing models never changes the originals,
  their paths or editorial decisions.

## Pages for browsing

Generated Markdown lists under `Browse/` would let someone open a topic
or tag in an ordinary reader. They would never appear as search results.
Today the folders are the only way to browse without the command.

## Proposed moves and link repairs

Archive would suggest a better home for a filed document, with the
reason and the affected links, and offer to repair links a move broke.
The owner would accept or reject each one. Today a caller previews and
performs a move it chose itself, and Archive reports broken links without
repairing them.

## Merging topics

Two names for one topic would become one on approval, with both names
kept for lookup. Today Archive records an alias: text that mentions the
alias gets the topic, but documents already filed under the other name
stay there.

## Reasons for a suggested relationship

Related would show where a suggested relationship came from, and rules
would suggest relationships too. Today every suggested relationship comes
from a caller and is listed without its source.

## Dates and kinds from rules

A local rule would infer a date or a kind. Today rules add only topics
and tags.

## Choosing the original among copies

A reader would choose which of several files carrying one identity is the
original. Today Archive decides by the last known path, and the reader
can only confirm the others as separate documents.
