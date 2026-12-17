# Editing outside Archive

Status: Proposed

## Refresh after a direct edit

A reader can edit a document in a text editor. After a successful
refresh, discovery reflects the saved text. Refresh leaves the prose
alone. A file that cannot be read is reported separately from a
confirmed removal.

A recognized move keeps the document's relationships and corrections.
Ambiguous copies or moves are surfaced for review. A reader can identify
the original and keep a copy as a distinct document. Archive never
silently assigns one document's decisions to both.

## Links and removal

Before an Archive-assisted move, the reader can inspect affected local
links. After a move, Archive updates its own views. Relative links in
authored prose may break in an ordinary reader. Archive reports known
breakage and offers repairs for review. It leaves ambiguous targets
unresolved. References from outside the collection may be unknown.

A refresh confirms an external removal when the file is gone, no moved
copy matches it and its folder can still be read. A missing file in an
unreadable folder is reported as unreadable instead. After a confirmed
removal, the document disappears from active results. Remaining references show a missing target. Refresh neither
recreates the file from cached text nor deletes linked attachments.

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
