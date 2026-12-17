# Make vector search optional and local

Status: Accepted

## Context

A reader can remember a problem without remembering the author's terms.
The collection must remain useful on a machine with no model installed.

## Decision

Archive can use local embeddings to supplement retrieval. The vector
index is disposable. Saving, organizing and finding records remain
available without it. Similarity alone carries no editorial authority.

## Alternatives considered

- Rely exclusively on words and explicit links. This misses useful
  candidates when the query and the writing use different vocabulary.
- Require a local embedding model. Every reader would pay the setup
  and resource cost even for exact lookups.
- Use hosted embeddings. Indexing could disclose the entire collection
  to a service and require connectivity.

## Consequences

Semantic coverage can differ between machines. Callers need to know
when it is limited. A reader's confirmed choices must survive changes
in the model or the loss of the index.
