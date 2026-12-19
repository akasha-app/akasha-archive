# Editing outside Archive

## Refresh after a direct edit

A reader can edit a document in a text editor. After a successful
refresh, discovery reflects the saved text. Refresh leaves the prose
alone. A file that cannot be read is reported separately from a
confirmed removal.

Archive recognizes a move by the identity it wrote into the file, and
the document keeps its relationships and corrections. A file another
tool wrote carries no identity. Moving it outside Archive counts as a
removal and a new document; moving it through Archive keeps its
reference.

When several files carry one identity, Archive treats the file at the
last known path as the original and reports the others for review. If
none is at that path, it treats one of them as the original. A reader
can confirm a reported copy as a document of its own. Archive never
silently assigns one document's decisions to both.

## Links and removal

Before an Archive-assisted move, the reader can see which documents link
to the one being moved. A move leaves the links in authored prose as they
are, so relative links may break. Related lists a document's broken links as
unresolved, and a link to a copy awaiting review counts as one.
References from outside the collection may be unknown.

Archive proposes a repair for a broken link when it knows what the link
led to: a document that moved or was merged into another since, or
whatever stood beside the document before it moved itself. It knows the
moves it performed or recognized on this computer. A link that could mean
several documents gets no proposal. Accepting a repair replaces only the
targets of the links and keeps the text it replaced, as a revision does.
A rejected repair is not proposed again unless the reader undoes the
rejection.

A refresh confirms an external removal when the file is gone, no moved
copy matches it and its folder can still be read. When a folder cannot
be read, Archive reports the folder as unreadable and removes nothing in
it. After a confirmed removal, the document disappears from results.
Links to it become unresolved. Refresh neither recreates the file from
cached text nor deletes linked attachments.

## Remove, restore and purge

Removing a document through Archive moves its file to the trash, inside
the archive directory. The document disappears from results, and links
to it become unresolved. The reader can see which documents link to it
before removing it, as with a move.

The trash lists what it holds and keeps each text readable as an
ordinary file. A restored document returns to its old place with its
reference, classification and relationships. If another file has taken
that place, the restored one gets a distinct name.

Purging erases the documents it names, along with the text this computer
kept from their revisions. It cannot be undone. Archive never purges anything
by itself, and it purges only what is already in the trash. Answers kept
for [retries](callers.md#retries) can repeat a purged text until the
retry period ends.

A document with a copy awaiting review cannot be removed until the copy
is confirmed, because the copy would take over its reference.

## Merge and split

A caller merges documents by choosing the one that remains and supplying
its new text, or leaving that text as it is. Archive never writes the
merged prose. The sources go to the trash. Their topics, tags and
relationships carry over to the remaining document as suggestions, so a
rejection made there still holds. Its date and kind stay as they were.

From then on the reference of a source leads to the remaining document.
Restoring a source gives it its own reference back and leaves the merged
text alone.

A caller splits a document by supplying the text of each new document
and what the original should say afterwards. The new documents are filed
beside the original unless a destination says otherwise. They carry its
topics and tags and are suggested as related to it.

If any document involved changed since the caller read it, nothing is
written, as with any [conflicting change](#conflicting-changes). An
interrupted merge or split can leave a passage in two documents, but
never in none.

## Conflicting changes

An assistant revising an existing document must identify the
[version](callers.md#references-and-versions) it read. Archive refuses
a stale replacement, preserves the current file and keeps the
proposed edit for comparison. A writer can reapply the edit after
reading the new version.

An independent editor can write during a save and may ignore coordination
with Archive. Archive checks the version again just before replacing a
file and keeps the bytes it replaced, so an edit saved in that last
instant can still be recovered. When safe replacement cannot be
ensured, Archive offers the revision separately. It cannot prevent
another program from overwriting files or recover history it never
observed.
