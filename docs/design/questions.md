# Design review

The reasoning behind the design. A **Decision** is what was chosen;
working directions, recommendations and hypotheses record the thinking
that led there and can go beyond what the command does. The
[specification](../spec/README.md) describes the command as it is, and
[not implemented yet](not-implemented.md) lists what is missing.

## How much filing should happen automatically?

**Working direction.** The best starting point varies by document.
Use a date for a dated diary entry, an established topic for a guide
with one clear home, and the inbox when several homes fit equally well.
An explicit destination takes precedence. The writer can always omit it.

Place once on intake. Refresh inferred tags and related documents
automatically. Offer later moves with the old path, destination, reason
and affected links. Even moving an inbox item requires accepting the
proposal. This costs a review step but keeps saved paths predictable.

**Decision.** Place once on intake, as described. Archive proposes
later moves and the repair of links a move broke, and leaves both to the
owner
([decision](../adr/20261220-propose-moves-and-link-repairs-for-the-owner-to-accept.md)).
It proposes a move only for a document in a folder Archive itself files
into: any other folder was someone's choice.

## Which paths should work without Archive?

**Hypothesis.** Someone browsing by topic wants diaries and guides
together without having two editable copies of either.

**Recommendation.** Generate disposable Markdown lists under `Browse/`.
For example, a Star Club page for the [walkthrough](../../README.md)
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

**Decision.** Generate them as recommended
([decision](../adr/20261220-generate-browsing-pages-as-disposable-files.md)),
but only once someone asks for them, so an archive nobody browses this way
gets no extra files. From then on a refresh keeps them current.

**Trade-off.** The default archive sits under the hidden directory of
Akasha, next to the other components. That keeps one root to back up and
needs no setup, but a person browsing their documents will not stumble
on it. Reporting the absolute path on every save, and letting a reader
choose a visible folder, keeps the files reachable without an Archive
command.

**Decision.** Keep the default and never prompt. Assistants and scripts
call Archive without a terminal, so a first-run question would block
them. A reader who wants a visible folder sets it once.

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

**Decision.** Use the header. Only the prose must stay untouched, and
an ID that travels inside the file survives moves made by any tool.
Archive adds a YAML front matter field to files it saves and leaves
other front matter fields alone.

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

**Decision.** Hints supplied with new writing guide its initial
placement: a destination wins, then a date for a diary, then a single
unambiguous topic, then the inbox. A topic hint may create a new topic
folder. Every later suggestion is a candidate. It never moves a file.

## How should we evaluate retrieval?

Japanese has no spaces between
words, so even search without a model depends on that choice. Character
n-grams need no dictionary but grow the index. A morphological analyzer
needs a dictionary and can miss names it does not know. Normalizing
full-width and half-width forms or kana variants also changes what
counts as a text match. Archive keeps its own indexes
([decision](../adr/20261218-keep-retrieval-independent-of-cortex.md)),
so model files and libraries are all it can share with Cortex.

Compare text-only and hybrid retrieval before selecting a model. Build
a small invented collection around the [field guide](../../README.md)
in English and Japanese, and mark the passages a reader would want for
each task:

| Reader's task | What to inspect |
| --- | --- |
| Look up “red lamp” | Does the exact passage remain easy to reach? |
| Ask about preserving night vision, in English and in Japanese | Does the guide surface even without the query words? |
| Compare a note about a traffic signal | Does shared wording about red lights crowd out useful results? |
| Ask for documents similar to “Red light” | Does the guide rank above notes that only share the word “red”? |
| Search diaries for the club's first frost | Does a selective filter still return the marked diary passage? |
| Search while half the collection lacks vectors | Do text matches still lead, and is the gap visible? |

Measure where the first marked passage appears, lookup latency, index
size and rebuild cost. Before running, write down how large a gain
would justify hybrid search or a given model.

**Decision.** Index NFKC-normalized text as overlapping three-character
sequences, so any verbatim query of three or more characters matches
without a dictionary, in Japanese and inside Latin words alike. A
shorter query scans the normalized text directly. A section is the
text under one Markdown heading, named by its heading path.

**Decision.** Use the small multilingual E5 model Cortex already installs
([decision](../adr/20261220-embed-passages-with-the-small-multilingual-e5-model.md))
and merge text and semantic rankings by reciprocal rank fusion. The
[evaluation](../../evaluation/README.md) holds the tasks, what decided and
the results. The model gives every text of one language a common
direction, so unrelated passages look alike and translations apart;
Archive subtracts it before comparing, and only then does a least likeness
separate an answer from noise.

## What should the command's requests look like?

**Working direction.** One command takes JSON requests, like Cortex
([decision](../adr/20261218-serve-callers-through-a-json-command-line.md)).
The [calling spec](../spec/callers.md) names operations, outcomes and
error conditions, and the [request format](../spec/requests.md) holds
field names and error codes. A content hash serves as the version because a caller
that read the file directly can compute it. A counter would need
Archive to observe every edit.

**Decision.** Each operation is a subcommand of `akasha-archive`, like
Cortex. A subcommand reads one JSON object, or one object per line,
from stdin. Request keys are kept for 30 days, long enough for an agent
to retry after an interrupted session. No MCP wrapper until a host
without a shell needs Archive.

## What should the first version preserve?

**Recommendation.** Support Markdown records, direct edits, local
discovery and explicit corrections in one trusted archive. Edit a
living guide in place. Keep the guide as issued on a particular night
as a separate dated record linked to the guide. A diary date need not
be unique. Ask before treating a correction as a new edition.

Allow ordinary relative attachment links. Defer managed attachment
imports, automatic revision history, enforced immutability and remote
synchronization. A folder copy can preserve
the current collection but cannot recover overwritten versions.

**Decision.** The first version has every operation in the
[calling spec](../spec/callers.md). What is left is listed in
[not implemented yet](not-implemented.md).

## How do these choices interact?

[Filing once and discovering later](filing-and-discovery.md) explores
an empty collection, an old path reused by another document, local
assets, interrupted saves and independent editors.
