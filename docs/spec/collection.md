# Keeping and finding documents

Status: Proposed

## Save without filing

A person or assistant can supply finished Markdown without choosing a
folder, tags or related documents. Archive preserves the supplied prose,
including its formatting. Readers can open the file directly.

A supplied destination wins. Otherwise Archive uses available context
to choose a readable home and a title-based filename. Unclear cases
go to an inbox visible in ordinary searches. A name collision leaves
the existing document intact and gives the newcomer a distinct name.
The writer gets the actual path even if further organization fails.

## Organize without rewriting

All operations work without model credentials, a local language model
or an active assistant. Archive never sends records to a model.
People, scripts and assistants can look up existing topics and aliases,
search for documents and supply optional topics, tags or related
documents at intake or later.

Archive distinguishes caller suggestions from explicit decisions and
rule matches. Suggestions alone cannot override a rejection. When no
caller supplies context, known names, text rules and explicit links
still contribute to discovery.

Inferred tags and related documents appear automatically with their
source. Readers can distinguish an authored link from a suggestion and
see why a suggestion appeared. Only resolved explicit links count as
backlinks. A shared tag alone never asserts that one author cited another.

A reader can confirm, reject or undo a classification or relationship.
The choice survives refresh and index loss. Repeating organization
with the same rules and unchanged inputs produces the same rule-based
results without accumulating duplicates. Refresh recomputes rule
matches while preserving explicit decisions.

Once filed, a document stays where the reader placed or found it until
someone accepts a move or moves it directly. Changing a title or
correcting a tag alone does not rename the file.

## Find and recover

Readers can combine folder, date, tag and text, then follow incoming
or outgoing links and explore suggested neighbors. A hit identifies
the current file and shows matching text or the reason it matched.
Unresolved links remain visible. A reader can tell when results are
incomplete or reflect an earlier scan.

Archive uses `archive/` under the absolute directory named by
`AKASHA_DATA`, defaulting to `~/.local/share/akasha` when unset.
Moving the whole archive, including editorial metadata and local rules,
preserves its records and choices. Readers can rebuild search, rule-based
classifications and backlinks without access to the old index.
Caller input needed to reproduce those results travels with the
collection. Rebuilding never asks the caller to repeat its analysis.
