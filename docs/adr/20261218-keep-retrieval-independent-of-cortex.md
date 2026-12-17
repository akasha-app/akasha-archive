# Keep retrieval independent of Cortex

Status: Proposed

## Context

Archive and Cortex both look up passages by meaning on the same
machine. Sharing one index or one running embedder would embed each
text once and let one query reach both memories and records. A reader
can also keep an archive without ever installing Cortex.

## Decision

Archive builds and queries its own indexes. Finding records never
requires a Cortex store or a running Cortex process.

## Alternatives considered

- Index Archive records in Cortex's store. Rebuilding or migrating one
  collection would affect the other, and the archive would stop being
  searchable without Cortex.
- Embed through a running Cortex process. Semantic search would fail
  whenever Cortex is stopped, absent or upgraded separately.

## Consequences

- A text indexed by both tools is embedded twice and stored twice.
- A caller that wants memories and records queries each tool.
- Both tools may still use the same model files or libraries.
