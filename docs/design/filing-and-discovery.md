# Filing once and discovering later

This explored the [design questions](questions.md) before the command was
written, and is kept for its reasoning. It does not describe the command:
there is no `Records/` folder, no generated page, no document folder and
no link history. [What was decided](#what-was-decided) lists the outcome,
the [specification](../spec/README.md) describes what works, and
[not implemented yet](not-implemented.md) lists what is missing.

## Start with an empty folder

An assistant writes “Field guide” for Star Club. It knows the club name
from the writing task. It supplies the name as a topic hint without
choosing a path. A dated diary follows. A third note, “Red light”, lacks
context until the author later adds “Star Club” to its text.

```text
archive/
  Records/
    Topics/Star Club/Field guide.md
    Diary/2026/12/2026-12-12 First frost.md
    Inbox/Red light.md
  Browse/
    Topics/Star Club.md
```

The first save can create a new topic from a single, unambiguous name
supplied as filing context. Its origin remains visible and correctable.
The diary gets a date-based home even though it names the club.
After the edit, the club page links to all three records. Rejecting
the offer to move “Red light” leaves it on that page. Rejecting the
topic removes it from the page. These are different decisions.

This trades one additional directory level for a clear boundary.
Destinations are relative to Records. Archive rejects paths that escape
it, including through symlinks. Only Records supplies originals.
Generated pages never generate backlinks. A hand-edited page blocks
replacement of that page until the edit is recovered or discarded.
Keep durable metadata and disposable indexes outside both trees.

## Who organizes the collection?

| Situation | Authoring assistant | Archive |
| --- | --- | --- |
| First mention | Supply a name if the intended topic is known | Reuse a unique name or alias, or register a new provisional topic from the hint |
| Next mention | Consult matching names and short examples when useful | Return candidates, respect exclusions and explain matches |
| Plain text only | No assistant required | Match known names and explicit links. Keep unknown terms searchable |
| Multiple matches | Supply context if available | Leave ambiguous matches as candidates. Avoid creating a folder per guess |
| Two names for one topic | Suggest a merge | On approval, retain both names for lookup and preserve document paths |

Treat near spellings as suggestions. Two clubs can have similar names.
Without hints or a matching rule, a first note may remain in the inbox
indefinitely. Full text and any supplied date still work. A person can
add a topic later. An assistant can also review inbox entries and
propose a topic through the same operations. Archive never launches
an assistant to perform that review.

The assistant can discover and propose vocabulary. Archive owns the
rules for applying it. A hint cannot override a prior exclusion. Topic
membership, tags and links can change without creating more folders.
Moving every file on reclassification would keep the physical tree
closer to today's taxonomy at the cost of previously shared paths.

## What survives a rebuild?

Keep the prose, document IDs, confirmed relationships, assignments,
exclusions, vocabulary and aliases with the portable collection. Preserve
accepted intake hints that cannot be inferred again. A provisional hint
must also survive if a rule depends on it. Search indexes, generated
pages and calculated backlinks can be discarded.

Consider a guide linking to a map. The map moves. A new checklist takes
the map's old path. A Markdown reader follows the path to the checklist.
A document ID on the map alone cannot reveal what the guide meant.

For links whose intended target Archive has recorded, retain the source
ID, identifiable link and target ID independently of the index. If the
path resolves to a different ID, report a mismatch and withhold the
backlink until resolved. If an edit makes the link unrecognizable,
surface uncertainty. Show confirmed relationships separately from
currently working citations. Offer a relative-link repair for review.

A link first seen after the swap has no recoverable prior intent.
A cheaper alternative is to track only explicit ID relationships and
treat all Markdown links as current paths. That gives up mismatch
detection for ordinary links. Neither option controls external readers.

## What moves together?

Keep a single Markdown file for text alone. For local assets, accept
a self-contained folder as one record, for example:

```text
Observing kit/
  Observing kit.md
  images/chart.png
```

Move the folder as a unit. Its entry document can keep
`![](images/chart.png)` unchanged. Exclude supporting files from
independent intake. A loose Markdown file with an external relative
dependency needs a warning before relocation. Offer to keep it in
place inside Records or accept a complete folder. Never silently collect
a parent directory. If only the prose is available, allow capture with
an explicit unresolved-reference report. This extends the original
first-version scope without requiring an attachment library.

## What may a writer replace?

**Create.** An assistant supplies a request key before its first attempt.
Persist the association with the original input and document ID as part
of recoverable creation. After a lost reply, the same key and input
return the same identity and its current location, even after a move.
A different payload conflicts. A new key permits an intentional copy.
If interrupted or missing, report pending or removed status instead of
creating a second record. Retain receipts across index rebuilds for the
promised retry period. Without a stable key, identical text alone cannot
establish that two saves were one request.

**Revise.** Writers using Archive coordinate updates against a shared
base version. Only one update from that base can succeed. On conflict,
keep the proposed text separately. An independent editor can still
write between a check and a replacement. A second check only narrows
that window.

For collections allowing uncoordinated edits, the conservative default
is to let assistants create records and refresh views automatically,
but return a separate revision for an existing original. That costs a
merge step. Direct replacement can be offered under an explicit
cooperative-writing agreement. Anyone bypassing it falls outside the
guarantee. The same limits apply to link repairs and moves.

## What was decided

- **A new topic hint creates a folder.** A single unambiguous name from
  the writing assistant is enough. Rejecting the topic later leaves the
  file where it is.
- **Links are current paths.** Archive resolves Markdown
  links against today's files and keeps ID relationships only for
  relationships recorded through Archive. Durable link history waits
  until a reused path proves to be a real problem.
- **Revise in place when the version matches.** A revision against the
  current version replaces the file. A stale one is kept separately.
  An editor can still write between the last check and the
  replacement, so Archive keeps the replaced bytes until the next
  revision of that document. Assistants need in-place revision to
  maintain living guides, and the kept bytes turn the remaining window
  from a silent loss into a recoverable one.
- **Self-contained Markdown only.** Document folders and their assets
  wait for a later release. A document whose relative links point
  outside the archive is still saved, with those links reported as
  unresolved; Archive never copies the targets.
