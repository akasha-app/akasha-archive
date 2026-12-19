# Filing documents

## Save without filing

A person or assistant can supply finished Markdown without choosing a
folder, tags or related documents. Archive preserves the supplied prose,
including its formatting. Readers can open the file directly.

A supplied destination wins. Otherwise Archive uses available context
to choose a readable home and a title-based filename. A topic supplied
by one of its aliases counts as the topic itself. Unclear cases
go to an inbox visible in ordinary searches. A name collision leaves
the existing document intact and gives the newcomer a distinct name.
The writer gets the actual path even if further organization fails.

## Date and kind

A record can carry a date and a kind. The date is the day the writing
is about, such as the evening a diary entry describes. The kind names
what the writing is, such as a diary entry, a guide or a memo. The
writer supplies them; Archive never infers either one, and neither comes
from file timestamps. A reader can correct both like any other
classification.

## Organize without rewriting

Filing and organizing work without any model or active assistant.
People, scripts and assistants can look up existing topics and aliases,
search for documents and supply optional topics, tags or related
documents at intake or later.

Archive distinguishes caller suggestions from explicit decisions and
rule matches. Suggestions alone cannot override a rejection. When no
caller supplies context, known names, text rules and explicit links
still contribute to discovery.

Inferred topics and tags appear automatically with their source. Readers
can distinguish an authored link from a suggested relationship. Only
resolved explicit links count as backlinks. A shared tag alone never
asserts that one author cited another.

A reader can confirm, reject or undo a classification or relationship.
Topics and tags that differ only in case or character width are the same.
The choice survives refresh and index loss. Repeating organization
with the same rules and unchanged inputs produces the same rule-based
results without accumulating duplicates. Refresh recomputes rule
matches while preserving explicit decisions.

Once filed, a document stays where the reader placed or found it until
someone moves it. Changing a title or correcting a tag alone does not
rename the file.

See [search and discovery](discovery.md) for how readers find records.

## Where the archive lives

One archive directory holds the records and everything that must
survive with them: editorial choices, document identities, local rules
and caller input. Search indexes live outside it, under the absolute
directory named by `AKASHA_DATA` (default `~/.local/share/akasha`),
which other Akasha tools share.

The archive directory defaults to `archive/` under that same root. A
reader can choose any other directory, such as a visible folder among
their documents. Every save reports the absolute path of the file it
wrote.

On Unix, the data root, the archive directory, Archive's own data inside
it and the search indexes are readable only by their owner when Archive
creates them. A data root or archive directory that already exists keeps
its permissions, so a reader can keep an archive in a folder they share.
Archive's own data and the indexes stay private even then: Archive
closes them again if it finds them open, where the file system allows.

## Move and rebuild the collection

Copying the archive directory preserves its records and choices.
Search indexes need not move. Readers can rebuild text search,
rule-based classifications and backlinks without access to the old
index. Rebuilding never asks the caller to repeat its analysis.
