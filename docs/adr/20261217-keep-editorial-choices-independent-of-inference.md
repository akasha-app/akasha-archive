# Keep editorial choices independent of inference

Status: Proposed

## Context

A reader removes a suggested tag. The same evidence may still exist
when the next organizer examines the document.

## Decision

Preserve explicit assignments and exclusions independently of derived
results. Give those choices precedence over inference.

## Alternatives considered

- Store only the resulting classifications. A missing tag would mean
  either “never suggested” or “deliberately rejected”.
- Freeze all classifications after a correction. Someone correcting
  one mistake would lose useful discoveries elsewhere.

## Consequences

Rebuilding derived data preserves corrections. A complete backup must
include editorial choices. A reader can reverse a choice without
disabling inference for the rest of the document.
