# Akasha Archive

Akasha Archive keeps finished writing readable and easy to find.

People, scripts and AI assistants use the same command to file Markdown,
find original passages and follow links. A person can still read and
edit the files directly. Archive never calls a generative LLM.

This is an experimental release: the request format can still change
between versions. What works today:

| Task | What works |
| --- | --- |
| File and organize | Save with or without a destination, apply local rules, track topics, tags and links, preview and perform moves |
| Search | Match words in English and Japanese, filter by folder, date, kind, topic and tag; with a local model, match meaning across both languages |
| Find similar writing | Compare wording and meaning with a document, a section or a quote |
| Browse | Generate pages that link to every document of a topic or tag, for any Markdown reader |
| Tidy up | Propose a better place for a filed document and repairs for links a move broke, each applied only when accepted |
| Explore relationships | Follow links and backlinks, shared topics and tags, confirmed and suggested relationships |
| Revise | Replace a passage or the whole text, with stale edits kept instead of applied |
| Read other archives | Search, read and cite the documents another Archive writes, without ever changing them |
| Remove and restore | Move a document to the trash, bring it back, or erase it for good |
| Merge and split | Make one document of several, or several of one, with text the caller writes; references to a merged document keep working |

[Not implemented yet](docs/design/not-implemented.md) lists what is
designed but missing.

## Install

On macOS with Apple Silicon or Linux on x86_64 or ARM64, with
[Homebrew](https://brew.sh):

```sh
brew install akasha-app/tap/akasha-archive
```

or with Nix:

```sh
nix profile install github:akasha-app/akasha-archive
```

Without either, download the archive for your platform and the matching
`.sha256` file from [GitHub Releases](https://github.com/akasha-app/akasha-archive/releases).
In a directory containing only that pair, run

```sh
shasum -a 256 -c ./*.sha256
tar -xzf ./*.tar.gz
mkdir -p "$HOME/.local/bin"
install -m 755 akasha-archive-*/akasha-archive "$HOME/.local/bin/akasha-archive"
"$HOME/.local/bin/akasha-archive" --version
```

The macOS release uses a self-signed certificate. See
[signing and trust](docs/release.md#macos-signing).

To build from source instead, with a current stable Rust and a C compiler:

```sh
cargo install --locked --git https://github.com/akasha-app/akasha-archive
```

This leaves out searching by meaning, which the other ways include. To
build it in on macOS or Linux, run this in a clone of the repository. It
needs `jq` and `xz`, and downloads ONNX Runtime:

```sh
ORT_LIB_PATH=$(bash scripts/fetch-runtime.sh) \
  cargo install --locked --path . --features local-search
```

To teach an assistant when and how to call the command, install its
skill. This repository is also a plugin marketplace that carries it. In
Claude Code:

```
/plugin install akasha-archive --marketplace akasha-app/akasha-archive
```

For Codex:

```sh
codex plugin marketplace add akasha-app/akasha-archive
codex plugin add akasha-archive@akasha-archive
```

In Claude Code the plugin also reminds the assistant, at most once per session,
when it finished a document and did not save it. This needs `bash`, `jq` and
`perl`. Turn it off with the plugin's "Remind to save" option.

For another assistant or a single project, the command can write the skill
it was built with into a directory. Use either this or the plugin, or the
assistant sees the skill twice:

```sh
akasha-archive install skills .agents/skills
```

Archive keeps documents in `~/.local/share/akasha/archive/data`. To keep them
somewhere more visible, or in a folder that a service synchronizes between your
computers, name an existing folder in `~/.local/share/akasha/archive/config.toml`:

```toml
data = "~/Documents/Writing"
```

On macOS and Linux, Archive creates its folders for your account alone. It
leaves the permissions of a folder that already exists as they are.
`AKASHA_DIR` puts everything below another directory. See
[folders and settings](https://github.com/akasha-app/akasha/blob/main/docs/spec/folders.md).

## Search by meaning

Text search works at once. To also find passages that say the same in
other words, or in the other language, install the embedding model:

```sh
akasha-archive install model
akasha-archive embed < /dev/null
```

The first command downloads about 130 MB from Hugging Face. The second
reads the collection on your own computer, which takes minutes for
thousands of documents; it can be interrupted and continued. Later changes
are picked up by the lookups themselves. Nothing you wrote leaves the
computer.

## Browse without the command

A document has one place, but can belong to several topics. To get a page
of links for each topic and tag under `Browse/`, run

```sh
akasha-archive browse < /dev/null
```

Every later `refresh` updates the pages. Delete the folder to stop it.

## Bring in what you already wrote

To file the Markdown files of another folder, look at what would happen
first:

```sh
echo '{"folder": "/Users/robin/Old notes"}' | akasha-archive import
```

The same request with `"confirmed": true` files copies of them under
`Old notes/` and leaves the folder as it was. Repeating it files only what
is new. See [the details](docs/spec/collection.md#import-a-folder).

## Read other archives

An assistant at work can find what you file at home without being able to
change it. Name the folder of that archive in `archive/config.toml`:

```toml
[references]
private = "/Volumes/Home/Akasha/Archive"
```

Lookups then cover both, and whatever comes from there has a reference that
begins with `private/`. Archive never writes to that folder and refuses to
change its documents. See [the details](docs/spec/collection.md#read-references).

## One evening, three ways back

An assistant saves a field guide and a diary entry. The author gives
neither a folder. A third note mentions only an unexplained red light.
Each operation reads JSON requests on stdin and writes one JSON response
per request. This example uses a temporary archive and formats the
responses with [jq](https://jqlang.org/):

```sh
(
  set -e
  AKASHA_DIR=$(mktemp -d)
  export AKASHA_DIR
  trap 'rm -rf "$AKASHA_DIR"' EXIT
  archive="$AKASHA_DIR/archive/data"

  # A local rule: a title that mentions frost gets the tag "frost".
  mkdir -p "$archive/.akasha"
  echo '{"tags": [{"tag": "frost", "title_contains": "frost"}]}' \
    > "$archive/.akasha/rules.json"

  echo "Save:"
  akasha-archive save <<'EOF' | jq -r '.relative_path'
{"key": "guide", "topics": ["Star Club"], "text": "# Field guide\n\nUse a dim red lamp to keep your eyes adjusted to the dark.\n"}
{"key": "diary", "date": "2026-12-12", "kind": "diary", "text": "# First frost\n\nAt Star Club we wrapped the eyepiece in a scarf.\n"}
{"key": "light", "text": "# Red light\n\nA red light blinked behind the shed.\n"}
EOF

  echo "Find by word, topic and date:"
  akasha-archive search <<'EOF' | jq -r '[.results[].title] | join(", ")'
{"query": "scarf"}
{"filters": {"topic": "Star Club"}}
{"filters": {"date_from": "2026-12-01", "date_to": "2026-12-31"}}
EOF

  echo "Edit the file directly, refresh, and find the new word:"
  diary="$archive/Diary/2026/12/2026-12-12 First frost.md"
  perl -pi -e 's/scarf/sleeve/' "$diary"
  akasha-archive refresh < /dev/null | jq -r '.changed[].relative_path'
  echo '{"query": "sleeve"}' | akasha-archive search \
    | jq -r '.results[].passages[].excerpt'
)
```

It prints:

```text
Save:
Topics/Star Club/Field guide.md
Diary/2026/12/2026-12-12 First frost.md
Inbox/Red light.md
Find by word, topic and date:
First frost
First frost, Field guide
First frost
Edit the file directly, refresh, and find the new word:
Diary/2026/12/2026-12-12 First frost.md
At Star Club we wrapped the eyepiece in a sleeve.
```

- **Save.** The topic the assistant supplied gives the guide its folder,
  and the date gives the diary entry its path. “Red light” stays
  searchable in the inbox. All three open in any text editor.
- **Organize.** The diary entry names a known topic, so it joins Star
  Club without a hint. The title rule adds the tag `frost`.
- **Find.** Remember the scarf, the club or the month? Each one leads
  back to the entry.
- **Edit.** After a refresh, “sleeve” finds the corrected entry. The
  path stays put.

A person saving the same diary entry with its date gets the same
placement and tag without an assistant. If nobody has introduced “Star
Club” as a topic yet, the phrase remains searchable as text. Adding the
topic later connects the entry.

Archive adds an `akasha-id` field to the front matter of a file it saves
and leaves the prose alone. The
[request format](docs/spec/requests.md) lists every operation and field.

## Connect a note to what explains it

An assistant organizing “Red light” can search for “red lamp”, read the
guide and suggest a connection. The suggestion never moves the note or
adds a citation. If the reader rejects it, Related stops suggesting the
pair and Similar marks it as rejected, whichever note the lookup starts
from.

A search for “preserving night vision” finds the guide only with the
[embedding model](#search-by-meaning), because the guide uses none of
those words. The result then says that the meaning matched, not the text.

## Read more

- [Concept](docs/concept.md): what Archive is and for whom
- Specification: [filing](docs/spec/collection.md),
  [search and discovery](docs/spec/discovery.md),
  [editing](docs/spec/editing.md), [calling Archive](docs/spec/callers.md)
  and the [request format](docs/spec/requests.md)
- [Decisions](docs/adr/) and the [design review](docs/design/questions.md)
  behind them
- [Not implemented yet](docs/design/not-implemented.md)

## Develop

Enter `nix develop` and run `just ci` for formatting, lint and tests.
[AGENTS.md](AGENTS.md) holds the project's conventions, and
[docs/release.md](docs/release.md) the release procedure.
