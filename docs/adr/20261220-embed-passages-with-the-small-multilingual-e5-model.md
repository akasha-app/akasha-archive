# Embed passages with the small multilingual E5 model

Status: Accepted

## Context

Vector search was to be optional and local, with no model chosen. The
collection mixes Japanese and English, and a question in one language
should reach a passage written in the other. The model runs on the
reader's own computer, without a graphics card or a service.

On an invented collection, questions in other words or in the other
language found their document among the first five results fifteen times
in sixteen with this model, and once in sixteen with text alone.

## Decision

Archive embeds passages and queries with the small multilingual E5 model.
It is the only model Archive supports.

## Alternatives considered

- Let each reader choose a model. Where a match begins depends on the
  model, so every choice would need an evaluation of its own.
- A larger multilingual model. Embedding a collection of two thousand
  documents already takes minutes with the small one.
- A model for each language. A question in one language would never reach
  a passage in the other.

## Consequences

- A change of model embeds the whole collection again and calls for a new
  evaluation.
- The reader downloads the model once, separately from the command.
