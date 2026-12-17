# Keep text generation in calling applications

Status: Accepted

## Context

An assistant writing a document often knows why it belongs with other
records. People and scripts need the same filing tools without an
assistant.

## Decision

Archive never invokes a generative LLM. Callers can supply context,
suggestions and editorial decisions through the same operations.

## Alternatives considered

- Let Archive prompt a local or hosted LLM to organize the collection.
  Archive would then own prompting, model access and decisions about
  which records to put into the model's context.

## Consequences

An assistant can change how it interprets a document independently of
Archive. Without a caller, organization relies on rules and existing
metadata. Retrieval can still surface candidate passages.
