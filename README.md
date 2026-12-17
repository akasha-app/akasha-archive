# Akasha Archive

Akasha Archive keeps finished writing readable and easy to find.

**Design draft.** There is no executable yet. The examples illustrate
the proposed experience.

People, scripts and AI assistants use the same tools to file Markdown,
find original passages and maintain links. A person can still read and
edit the files directly. Archive never calls a generative LLM.

| Task | Available without a model | With optional local embeddings |
| --- | --- | --- |
| File and organize | Choose a path, apply rules, track tags and links | Same behavior |
| Search by question | Match words and filter by metadata | Also find passages phrased differently |
| Find similar writing | Compare wording with a source document | Also compare meaning |
| Explore relationships | Follow links, topics and tags | Also see semantic candidates |

## One evening, two ways back

An assistant saves a field guide and a diary entry. The author gives
neither a folder. A third note mentions only an unexplained red light.

```text
archive/
├── Topics/
│   └── Star Club/
│       └── Field guide.md
├── Diary/
│   └── 2026/
│       └── 12/
│           └── 2026-12-12 First frost.md
├── Inbox/
│   └── Red light.md
└── Browse/
    ├── Topics/
    │   └── Star Club.md
    └── Tags/
        └── frost.md
```

1. **Save.** The entry titled “First frost” says “At Star Club we
   wrapped the eyepiece in a scarf.” It carries a diary date. The
   assistant supplies “Star Club” as the guide's topic. Both documents
   open in any text editor.
2. **Organize.** The date supplies the diary path. A known name
   connects the entry to Star Club. A title rule adds the tag
   `frost`. “Red light” stays searchable in the inbox.
3. **Find.** Remember the club? Open `Browse/Topics/Star Club.md`
   and follow a relative link to either document. Remember only the
   scarf? Search the text for “scarf”. Know the night? Open December.
4. **Edit.** A reader corrects “scarf” to “sleeve” in the diary.
   After refresh, “sleeve” finds the entry. The path stays put.

A person saving the same diary entry with its date gets the same
date-based placement and title rule without an assistant. If nobody
has introduced “Star Club” as a topic yet, the phrase remains searchable
as text. Adding the topic later lets a refresh connect the entry.

The tree shows reader-facing files. Folder names and generated browse
pages are proposals. Only one copy of each document needs editing.

## Find a passage without remembering its words

Suppose the field guide says “Use a dim red lamp to keep your eyes
adjusted to the dark.” A search for “preserving night vision” might
surface that passage with local embeddings. Without them, a reader can
search for “red lamp” or browse Star Club. Either way the result opens
the guide itself.

An assistant organizing “Red light” can ask for similar documents,
read the matching section and propose a connection. The match alone
never moves the note or adds a citation. If the reader rejects the
connection, Related stops suggesting it and Similar marks it as
rejected, whichever note the lookup starts from.

## Review the design

Start with the [concept](docs/concept.md) and
[open decisions](docs/design/questions.md).

Accepted decisions keep [generation with callers](docs/adr/20261217-keep-text-generation-in-calling-applications.md)
and [vector search optional and local](docs/adr/20261217-make-vector-search-optional-and-local.md).
Proposals cover
[one authoritative file](docs/adr/20261217-keep-one-authoritative-file-per-document.md),
[editorial choices](docs/adr/20261217-keep-editorial-choices-independent-of-inference.md),
[retrieval independent of Cortex](docs/adr/20261218-keep-retrieval-independent-of-cortex.md)
and [a JSON command line for callers](docs/adr/20261218-serve-callers-through-a-json-command-line.md).
The draft specifications describe [filing](docs/spec/collection.md),
[search and discovery](docs/spec/discovery.md), [editing](docs/spec/editing.md),
[calling Archive](docs/spec/callers.md) and its [request format](docs/spec/requests.md).
