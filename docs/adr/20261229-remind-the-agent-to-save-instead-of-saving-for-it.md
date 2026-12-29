# Remind the agent to save instead of saving for it

Status: Accepted

## Context

An assistant that knows how to save still forgets to. Its attention is on the
question when it writes the report, and the report then exists only in a
conversation nobody opens again. A program can see that a long, structured text
was written and not saved, but not whether the text is finished or worth
keeping.

## Decision

When a turn seems to end with a finished document that was not saved, the
assistant is reminded, and it decides whether to save.

## Alternatives considered

- Save every long answer automatically. The archive would fill with drafts and
  progress reports, and searches would find those before the finished writing.
- Rely on the skill alone. An assistant reads it when it already means to save,
  which is the moment that does not come.
- Ask the person each time. They would have to judge every long answer, and the
  assistant already knows what the text was for.

## Consequences

- A document can still go unsaved when the assistant decides against it.
- The assistant is sometimes reminded of a text that is not worth keeping.
