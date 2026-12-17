# Keep LLM use in calling applications

Status: Proposed

## Context

An assistant writing a document often knows its subject and purpose.
People and scripts also need to organize the same collection without
setting up a model.

## Decision

Archive exposes the same operations to all callers. Any use of a large
language model belongs to the caller. Archive neither runs nor invokes
one, including during background organization.

## Alternatives considered

- Offer an optional model integration inside Archive. It could discover
  relationships while no assistant is active, but Archive would have to
  manage model access and decide which records to share with it.

## Consequences

Archive can organize and retrieve writing independently of any model.
Connections that require interpreting context beyond the available
rules depend on a caller supplying that insight.
