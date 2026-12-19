# Not implemented yet

What Archive is meant to do and the command does not do today. The
[specification](../spec/README.md) describes only what works. When one of
these is built, its promises move there. The reasons and open choices are
in the [design review](questions.md).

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
