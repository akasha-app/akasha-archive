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

On request, Archive proposes a move for a document it filed whose topic,
date or kind now gives it another home, with the reason and the documents
whose links the move would break. A document in a folder the reader chose
is left out, as is one that still belongs to the topic of its folder. The
reader accepts a proposal by performing the move. A rejected home is not
proposed again unless the reader undoes the rejection.

See [search and discovery](discovery.md) for how readers find records.

## Browse by topic and tag

On request, Archive writes a page of links for each topic and tag under
`Browse/` in the archive, and one that leads to them all, so that any
Markdown reader can open a topic and reach every document in it, wherever
it is filed. A refresh keeps the
pages current from then on, until the reader deletes them.

The pages are not documents: no lookup returns them and their links do
not count as backlinks. Archive never overwrites or deletes a page someone
edited, nor a file the reader put there; it reports them until they are
moved or deleted. A document the reader keeps under `Browse/` is a document
like any other.

## Where the archive lives

One archive directory holds the records and everything that must
survive with them: editorial choices, document identities, local rules
the topics, tags and relationships callers supplied, and the trash. Search indexes
and what serves only one computer live outside it, under the absolute
directory named by `AKASHA_DATA` (default `~/.local/share/akasha`),
which other Akasha tools share. That directory stays on one computer.

The archive directory defaults to `archive/` under that same root. A
reader can choose any other directory, such as a visible folder among
their documents. Every save reports the absolute path of the file it
wrote.

On Unix, the data root, the archive directory, Archive's own data inside
it, the search indexes and the state of this computer are readable only
by their owner when Archive creates them. A data root or archive directory that already exists keeps
its permissions, so a reader can keep an archive in a folder they share.
Archive's own data, the indexes and the state stay private even then:
Archive closes them again if it finds them open, where the file system
allows.

## Use one archive on several computers

A service that synchronizes files, such as iCloud Drive, can share the
archive directory between computers. Each computer keeps its own
`AKASHA_DATA`. Choices made on any of them reach the others with the
files. Choices made apart are all kept, and where two contradict each
other the later one wins.

Archive takes in what arrived when a command starts and on a refresh. A
document that has not arrived yet is not treated as removed, and one moved
on another computer keeps its reference in whatever order the files
arrive. When the
service sets aside a second copy of a document edited on two computers,
a refresh reports it like any other
[copy](editing.md#refresh-after-a-direct-edit).

Some things stay on the computer where they arose: the answers kept for
[retries](callers.md#retries), the references of suggestions, proposals
kept from a revision, the bytes a revision replaced and where documents
were before they moved.

## Move and rebuild the collection

Copying the archive directory preserves its records and choices, but
not what stays on one computer.
Search indexes need not move. Readers can rebuild text search,
rule-based classifications and backlinks without access to the old
index. Rebuilding never asks the caller to repeat its analysis.
