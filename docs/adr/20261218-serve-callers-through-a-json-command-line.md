# Serve callers through a JSON command line

Status: Proposed

## Context

Assistants, scripts and people all need to save, revise and find
records. Cortex already serves agents through a local command that
reads JSON, with a skill that teaches them when to call it. An
assistant that uses both should not need two ways of calling tools.

## Decision

Archive is one local command that reads JSON requests and writes JSON
responses, with an installable skill that teaches assistants when and
how to call it.

## Alternatives considered

- Serve the operations over MCP. Hosts without a shell could call
  Archive and tools would carry typed schemas, but scripts and people
  would need an MCP client, and the agent guidance would differ from
  Cortex's.
- Run an HTTP service. Every caller would depend on a process being up.
- Offer only a library. Assistants and shell scripts could not call it
  without writing a program first.
- Let assistants edit the files directly. Archive could not record
  decisions, detect stale revisions or return identities.

## Consequences

- An assistant needs shell access to the command. A host without one
  cannot use Archive until something wraps the command.
- Loading a local embedding model is paid per process, so a caller
  making many lookups sends them to one process.
- The request and response shapes become a format Archive defines for
  others, and a change to them is a change in behaviour.
