# Design review

## How much filing should happen automatically?

**Working direction.** The best starting point varies by document.
Use a date for a dated diary entry, an established topic for a guide
with one clear home, and the inbox when several homes fit equally well.
An explicit destination takes precedence. The writer can always omit it.

Place once on intake. Refresh inferred tags and related documents
automatically. Offer later moves with the old path, destination, reason
and affected links. Even moving an inbox item requires accepting the
proposal. This costs a review step but keeps saved paths predictable.

## Which paths should work without Archive?

**Hypothesis.** Someone browsing by topic wants diaries and guides
together without having two editable copies of either.

**Recommendation.** Generate disposable Markdown lists under `Browse/`.
For example, the Star Club page in the [walkthrough](../../README.md)
could contain just these links:

```markdown
- [Field guide](../../Topics/Star%20Club/Field%20guide.md)
- [First frost](../../Diary/2026/12/2026-12-12%20First%20frost.md)
```

Ordinary Markdown readers can follow them. The cost is extra files,
stale links between refreshes and duplicate hits in folder-wide text
search. An index alone keeps the tree smaller but loses this way in.
Keep generated pages out of normal intake. If a reader edits a generated
page, preserve the edit and flag the conflict before regeneration.

## How should a file carry its identity?

**Test case.** Someone moves “Field guide” and changes its opening
paragraph before Archive runs again. Someone else copies the original.

**Recommendation.** Give each managed document a stable ID in a small
Markdown metadata header. Keep it out of the filename. A move with a
unique ID remains recognizable. Two copies carrying one ID require
review. Never pick a winner by modification time.

A separate catalog leaves the entire input file byte-for-byte intact
but loses the association on some external moves. A path as identity
makes every rename a new document. The choice depends on whether the
whole file or only its prose must stay untouched.

## How far can classification go?

**Recommendation.** Start with explicit hints, configured names and
aliases, literal links and reproducible text rules. Let an authoring
assistant supply context at intake. A mention of “Mercury” alone cannot
distinguish a planet from a boat with that name.

An assistant can search for “night vision”, inspect a matching guide
and suggest it as related to “Red light”. Archive can show the source
of that suggestion without treating it as a citation. Optional local
embeddings can help find the guide. The caller decides whether to use
a generative model and what material to share with it.

**Open question.** Which caller suggestions should immediately affect
filing, and which should appear only as candidates? A topic supplied
with new writing could guide its initial placement. A later suggestion
about an existing record should leave its path alone.

## What should the first version preserve?

**Recommendation.** Support Markdown records, direct edits, local
discovery and explicit corrections in one trusted archive. Edit a
living guide in place. Keep the guide as issued on a particular night
as a separate dated record linked to the guide. A diary date need not
be unique. Ask before treating a correction as a new edition.

Allow ordinary relative attachment links. Defer managed attachment
imports, automatic revision history, enforced immutability, remote
synchronization and permanent deletion tools. A folder copy can preserve
the current collection but cannot recover overwritten versions.

## How do these choices interact?

[Filing once and discovering later](filing-and-discovery.md) explores
an empty collection, an old path reused by another document, local
assets, interrupted saves and independent editors.
