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

## Import a folder

Writing kept elsewhere, such as the folder of a note-taking app, can be
filed at once. Archive copies every Markdown file below the folder and
keeps the folders they were in, so links between them still work. It never
changes the folder it reads, and it replaces no document: when one already has
the place of a file, everything new goes into another folder beside it. Each copy is a
document like any other saved one. Its own front matter counts before what
the caller says about the whole folder.

Without a confirmation, an import only shows what it would file and where. A
file whose text the archive already holds is skipped, so an import that
was interrupted, or whose folder has grown, can be repeated. One that was
revised in the archive since counts as new. Links from new documents to ones
filed elsewhere before stay visible as unresolved. Hidden files and folders,
links and files other than Markdown are passed over, and a file that cannot be
read is named.

To read another archive without copying it, name it as a
[reference](#read-references).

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

One archive directory holds the documents and everything that must
survive with them: editorial choices, document identities, local rules,
the topics, tags and relationships callers supplied, and the trash.

Archive keeps its own things in `archive/` below the directory of Akasha,
in the folders every component has. `data/` is the archive directory unless
the person names another one in `archive/config.toml`, such as a visible
folder among their documents. `cache/` holds the search indexes and the
embedding model and can be deleted at any time. `local/` holds what serves
this computer alone. Where that directory is, what the settings look like and
which are refused is in [folders and settings](https://github.com/akasha-app/akasha/blob/main/docs/spec/folders.md).
Settings that cannot be used stop every command before it writes anything.
No command of Archive writes them. Every save reports the absolute path of
the file it wrote.

On Unix, what Archive creates for itself is readable only by its owner, and
Archive closes it again if it finds it open, where the file system allows. An
archive directory that already exists keeps its permissions, so a reader can
keep an archive in a folder they share. Archive's own data inside it stays
private even then.

## Use one archive on several computers

A service that synchronizes files, such as iCloud Drive, can share the
archive directory between computers. The rest of the directory of Akasha stays
on each. Choices made on any of them reach the others with the files. Choices
made apart are all kept, also when the service leaves two versions of a file
that holds them, and where two contradict each other the later one wins.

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
were before they moved. They belong to one archive. They follow it when the
person moves its directory, and one made anew in the same place starts
without them.

## Read references

Archive can also find and read the documents another Archive writes, such as
those kept at home when this one is at work. The person names their folders as
references in the [settings](https://github.com/akasha-app/akasha/blob/main/docs/spec/folders.md#data-elsewhere-and-references).

Search, Similar, Read, Related and the vocabulary cover all references.
Whatever comes from one names it, and its documents have references that begin
with the name, as in `private/01k2`. A caller uses such a reference like any
other. All documents are ranked in one list, to which the limit applies, and
the own archive comes first on a tie. The choices and rules of an archive
apply to its own documents only, and Related stays within the archive its
document is in.

Nothing is written below the folder of a reference, and reading works without
permission to: Archive files, moves and repairs nothing there, generates no
pages and notes no choices. A request to change something that names one of its
documents is refused, also one that relates it to an own document.

What Archive needs to search a reference it keeps in its `cache/`, apart from
its own index. It reads the references anew for each command that covers them.
A document that was edited, moved or removed there is treated so here from
then on, and nothing of a removed one stays, neither its text nor what was
computed from it. After a reference is taken out of the settings or gets
another folder, the next command deletes everything kept of it.

A folder that is not there is passed over, and one without documents has none
to offer. When a folder is there but cannot be read, the answer still holds
what the rest gave and names the reference. One of which only some files
cannot be read is searched and named as well; a document found there earlier
stays in results, marked as changed, as in the
[own archive](discovery.md#when-the-index-is-missing-or-out-of-date).

## Move and rebuild the collection

Copying the archive directory preserves its records and choices, but
not what stays on one computer.
Search indexes need not move. Readers can rebuild text search,
rule-based classifications and backlinks without access to the old
index. Rebuilding never asks the caller to repeat its analysis.
