# Akasha Archive

Akasha Archive keeps finished writing readable and easy to find.

**Design draft.** There is no executable yet. The examples illustrate
the proposed experience.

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
   guide already belongs to Star Club. Both open in any text editor.
2. **Organize.** The date supplies the diary path. A known name
   connects the entry to Star Club. A title rule adds the tag
   `frost`. “Red light” stays searchable in the inbox.
3. **Find.** Remember the club? Open `Browse/Topics/Star Club.md`
   and follow a relative link to either document. Remember only the
   scarf? Search the text for “scarf”. Know the night? Open December.
4. **Edit.** A reader corrects “scarf” to “sleeve” in the diary.
   After refresh, “sleeve” finds the entry. The path stays put.

The tree shows reader-facing files. Folder names and generated browse
pages are proposals. Only one copy of each document needs editing.

## Review the design

Start with the [concept](docs/concept.md) and
[open decisions](docs/design/questions.md).

Proposed decisions cover [one authoritative file](docs/adr/20261217-keep-one-authoritative-file-per-document.md)
and [editorial choices](docs/adr/20261217-keep-editorial-choices-independent-of-inference.md).
The draft specifications describe [discovery](docs/spec/collection.md)
and [editing](docs/spec/editing.md).
