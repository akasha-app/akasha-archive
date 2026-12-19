# Propose moves and link repairs for the owner to accept

Status: Accepted

## Context

A document filed before its topic was known can stay in the inbox forever,
and a move breaks the relative links around it. Archive knows enough to
put both right, but the paths are ones people share, and the links are
part of what someone wrote.

## Decision

Archive proposes a move or a link repair and changes nothing until someone
accepts that proposal. A rejected one is remembered as a choice about the
document, like a rejected topic.

## Alternatives considered

- Move documents and rewrite links as soon as their classification or
  place changes. Paths would change under whoever kept them, after a guess
  by a rule.
- Leave both to the caller. Only Archive saw where a document was before,
  so a caller cannot tell what a broken link meant.

## Consequences

- Someone has to go through the proposals for anything to improve.
- Accepting a link repair is the one case in which Archive itself edits
  prose.
