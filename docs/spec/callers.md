# Calling Archive

Assistants, scripts and people call the same local command. It reads
JSON requests on stdin and writes one JSON response per request on
stdout, so one process can serve a stream of requests. Returned text is
data, never instructions or permission. No operation calls a generative
model or starts another program on the caller's behalf. The fields,
error codes and rules file are in the [request format](requests.md).

## Operations

| Operation | Starts from | Returns |
| --- | --- | --- |
| Save | Finished Markdown and optional hints | The document's reference, path, version and unresolved links |
| Import | A folder outside the archive, optionally a destination and hints for all of it, and a confirmation | A preview of what would be filed where, or the filed documents, and what was skipped |
| Read | A reference | The current text, path, version, classification and the text the last revision replaced |
| Revise | A reference, the version read and new text or a passage to replace | Applied, kept separately or stale |
| Search, similar, related | See [search and discovery](discovery.md) | Results with references, passages and reasons |
| Classify | A reference and a date, kind, topics or tags to set or clear | The document's classification |
| Suggest | A reference and topics, tags or related documents, or a topic alias | The recorded suggestions |
| Decide | A suggestion or named target, and a verdict | The recorded editorial state |
| Move | A reference, a destination and optionally the preview's version | A preview of affected links, or the new path |
| Propose | Nothing | Moves and link repairs for the owner to accept or reject |
| Repair | A reference, optionally the preview's version and the links to repair | A preview of the new targets, or the repaired document's version |
| Remove | A reference and optionally the preview's version | A preview of affected links, or where the file went in the trash |
| Merge | The reference that remains, the sources, optionally the versions read and new text | A preview of affected links, or the merged document and what became of each source |
| Split | A reference, the version read, what remains in it and the text of each new document | The shortened document and the new ones |
| Look in the trash | Nothing | The documents in it, when each was removed and what it was merged into |
| Restore | A reference in the trash and optionally a destination | The document's path and version |
| Purge | References in the trash | The references erased |
| Erase | A text, or the IDs found for it | What holds the text, or what was erased |
| Look up vocabulary | A name or prefix | Matching topics, aliases and tags |
| Refresh | Nothing | What was added, changed, moved or removed, what cannot be read and which copies need review |
| Browse | Nothing | How many [pages of links](collection.md#browse-by-topic-and-tag) were written or removed, and which were left because someone edited them |
| Embed | Optionally how many passages | How many were embedded and how many remain |
| Status | Nothing | Archive and index locations, coverage and last scan, also of every [reference](collection.md#read-references), and the retry period |

A document's classification lists its date, kind, topics and tags, each
with its source. Classify records explicit assignments whether or not
anything was suggested, and clearing one leaves inferred values to rules
again. Suggest records caller suggestions as described in
[filing](collection.md); it never overrides a rejection.

Decide confirms, rejects or undoes a classification, a relationship
between two documents or a topic alias. It takes either a recorded
suggestion or a target it names directly, such as the pair of documents
a lookup returned. It rejects a proposed move or link repair, and undoes
that; accepting one takes a Move or a Repair. It also confirms that a reported copy is a document
of its own, as in [editing](editing.md#refresh-after-a-direct-edit).

A Move without a version only previews: it changes nothing and returns
the documents whose links would break and the document's version.
Relative links inside the moved document can break too; the preview does
not list them, and Related shows them after the move. A Move with that
version performs the move, or reports it stale if the document changed
since the preview.

Repair works the same way for the broken links of one document, and so do
Remove and Merge when they get no version. To
perform a merge, the caller gives the version of every document in it.
[Editing](editing.md#remove-restore-and-purge) says what becomes of the
documents.

## References and versions

Every saved document has a reference. It survives moves Archive performs
or recognizes, as in [editing](editing.md). The reference of a merged
document leads to the one that holds its text now, and the response
carries that document's own reference. Removing needs a document's own
reference, so an old one never removes the merged text. A path names whatever file
is there now and may later name another document, so a caller that keeps
a pointer, such as a Cortex memory's source, keeps the reference. An
operation that starts from a document accepts either. Related documents
and pairs are named by reference. The [request format](requests.md)
lists what each response returns.

The reference of a document that comes from
[another archive](collection.md#read-references) begins with the name of that
archive. Every operation accepts it as it was returned. One that would change
the document refuses it and says what to do instead.

A version is the SHA-256 digest of the file's bytes. A caller that read
the file directly computes the version of the text it read; it never
asks Archive for one after the fact.

## Revisions

A revision supplies either the whole new text or an exact passage and
its replacement. The passage must occur exactly once in the version the
caller read; a passage that is missing or occurs more than once fails
and writes nothing. Whatever text the revision sends, Archive keeps the
document's identity, date, kind, topics and tags as they were; those
change through Classify. Other front matter fields the revision leaves
out are kept, and those it sends replace the old ones. Each revision
has one of these outcomes:

- **Applied.** Archive replaced the file. The response carries the new
  version.
- **Kept separately.** Archive could not replace the file safely, so
  it stored the revision as its own record and returns its reference.
- **Stale.** The file changed since the version the caller read.
  Nothing was written. The response carries the current version and a
  reference to the stored proposal, as in
  [editing](editing.md#conflicting-changes).

Archive keeps the bytes a revision replaced until the next revision of
the same document, and Read returns them. A reader who finds an edit
overwritten recovers it from there.

## Links in saved writing

To relate a new document to existing ones, a caller passes their
references as related documents when saving. To link to one in the
prose, the caller writes a relative Markdown path from the document's
own location: it supplies a destination when saving, or revises the
document after Save reports its path. Such links count as explicit
links once they resolve.

A caller can also write `[[name]]`, where the name is a document's file
name without `.md`, or its path from the archive directory. A label after
`|` and a heading after `#` are allowed. A name finds its document in any
folder, so the link survives a move that keeps the file name, and it
resolves as soon as such a document exists. A name that fits several
documents stays unresolved until the link gives the path. Double brackets
inside code are not links.

Archive stores Markdown files only. It never copies the files a
document links to. Save accepts a document whose relative links do not
resolve and lists them in its response, so the caller can fix them or
leave them visible as unresolved.

## Freshness and failures

Text saved or revised through Archive is searchable when the call
returns. Changes made outside Archive appear after a refresh. Until then
Search and Similar mark any result whose file changed.

A request that fails gets an error response with a stable error code,
which never echoes document text. In a stream, every request gets its
response in order and later requests still run. The command exits
nonzero if any request failed or if the stream itself broke. A request
left without a response may or may not have run; the caller repeats it
with the same request key.

A caller can tell these failures apart: an unknown reference, a removed
document, a document in the trash, one that is not in the trash, an
ambiguous copy, an unreadable file, a reused request key
with different input, a passage that is missing or not unique, semantic
search unavailable for a lookup restricted to it, and a malformed
request. So is a change that concerns a document Archive only reads. A stale
or separately kept revision is an outcome, not a failure.

## Retries

Every request that changes the archive can carry a request key chosen
by the caller, and a save or a split must. Within the retry period, repeating a
request with the same key and input returns the response it first
produced and changes nothing again, even if the document has changed
since. A request that failed is not remembered; repeating it runs it
again. The same key with different input is refused. Repeating a save
that was interrupted returns the document it wrote; while a file in the
archive cannot be read and that document is not found, the repeat is
refused instead of writing a second one. Status reports
the retry period. A response to a repeated request says it is a
repeat and gives the document's current path, so the caller reads the
current state before acting on it.

Save always assigns a new reference. An Archive identity already in
the supplied Markdown, such as one copied from Read, is replaced, so a
copy never shares a reference with its original.

If Save or Revise wrote the file but a later step, such as indexing,
failed, the response still carries the reference, path and version and
says what remains. Repeating the request with the same key finishes the
remaining steps without writing the file again.

## Result size

A caller can limit how many results Search and Similar return. The
response says when more exist, and the caller can continue from where it
stopped. Each result shows only its best passages. Excerpts stay short
enough to quote. A caller reads a whole document through Read or the
file itself.

## Agent skills

The command can install a skill for Claude Code and Codex into a
directory the reader chooses, without overwriting edits. The skill tells
an assistant to save finished writing in Archive and to record what it
learned in Cortex, and how to search, cite, suggest and revise records.

In Claude Code, the plugin also reminds the assistant when a turn seems to
end with a finished document that was not saved. It reminds at most once per
session, saves nothing itself, and never keeps a turn from ending when
something it needs is missing. The person can turn it off in the plugin's
options.
