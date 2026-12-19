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
to the one being moved. Archive never rewrites links in authored prose,
so relative links may break. Related lists a document's broken links as
unresolved, and a link to a copy awaiting review counts as one.
References from outside the collection may be unknown.

A refresh confirms an external removal when the file is gone, no moved
copy matches it and its folder can still be read. When a folder cannot
be read, Archive reports the folder as unreadable and removes nothing in
it. After a confirmed removal, the document disappears from results.
Links to it become unresolved. Refresh neither recreates the file from
cached text nor deletes linked attachments.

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
