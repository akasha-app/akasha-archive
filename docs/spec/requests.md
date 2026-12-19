# Request format

The JSON that callers write to `akasha-archive` and read back, and the
rules file people write by hand. The behaviour behind each operation is
in [calling Archive](callers.md).

## Invocation

```sh
akasha-archive <operation> [--record <name>] < requests.json
akasha-archive install skills <dir>
akasha-archive install model
akasha-archive --version
```

The operation is one of `save`, `read`, `revise`, `search`, `similar`,
`related`, `classify`, `suggest`, `decide`, `move`, `propose`, `repair`,
`remove`, `merge`, `split`, `trash`, `restore`, `purge`, `vocabulary`,
`refresh`, `browse`, `embed` and `status`. Stdin holds JSON objects, one after another;
whitespace or newlines separate them. Empty stdin counts as one empty
object. Each object gets one response on its own line of stdout. The
exit status is zero only when every request succeeded and the stream
parsed.

`install skills <dir>` writes `<dir>/akasha-archive/SKILL.md` without
reading stdin and answers `{"installed": ["akasha-archive"]}`. It leaves
an identical file alone, with the same answer, and refuses with
`skill_conflict`, without writing, when the file there differs.

`install model` downloads the embedding model into the data directory and
answers with its name in `installed`. When it is already there, it checks
the files instead. It fails with `install_error` when the files are not the
expected ones, and with `semantic_unavailable` in a build without embeddings.

`--version` prints the command's name and version.

Any other arguments print the usage and fail without reading stdin.

`--record` gives the `record` of every request that names none itself.

`AKASHA_DATA` names the data directory and `AKASHA_ARCHIVE` the archive
directory, as in [filing](collection.md#where-the-archive-lives). Both
must be absolute paths. An archive directory that lies in `archive-records`
in the data directory, or holds it, fails with `invalid_configuration`, since
Archive keeps and deletes the indexes of other records there.

## Common fields

| Field | In | Meaning |
| --- | --- | --- |
| `key` | Requests that change the archive | Request key for retries; required by `save` and `split`; must not start with U+001F |
| `reference` | Requests and responses | The document's reference |
| `path` | Requests | A path relative to the archive directory, instead of `reference` |
| `path` | Responses | The absolute path of the file |
| `relative_path` | Responses | The path relative to the archive directory |
| `version` | Requests and responses | SHA-256 of the file's bytes, in lower-case hex |
| `record` | Requests | The [record](#other-records) to restrict the request to |
| `record` | Responses | The record something comes from, only when it is not the own one |
| `unreadable_records` | Responses of lookups, `status` and `embed` | The records whose archive could not be read, or not all of it; left out when there are none |
| `repeat` | Responses to requests with a key | `true` when the response repeats a stored one |

Dates are `YYYY-MM-DD`. A request field Archive does not know is ignored.
`related`, `pair` and `original` hold references, and `copy` holds a path
relative to the archive directory.

## Operations

| Operation | Request fields | Response fields |
| --- | --- | --- |
| `save` | `key`, `text`; hints `destination`, `title`, `date`, `kind`, `topics`, `tags`, `related` | `reference`, `path`, `relative_path`, `version`, `unresolved_links`, `repeat` |
| `read` | `reference` or `path`, or a proposal's reference | `reference`, `path`, `relative_path`, `title`, `text`, `version`, `changed`, `classification`, `replaced`; for a proposal `reference`, `document`, `text` |
| `revise` | `reference` or `path`, `version`, and `text` or `passage` (`old`, `new`) | `outcome`, `reference`; when applied `version`, `path`, `relative_path`, `unresolved_links`; when stale `current_version`, `proposal`; when kept separately `proposal` |
| `search` | `query`, `filters`, `mode`, `limit`, `cursor` | `results`, `more`, `cursor`, `sources`, `last_scan` |
| `similar` | `reference` or `path` with optional `heading`, or `quote` with optional `reference`; `mode`, `limit`, `cursor` | As `search`; each result also has `rejected` and `score`, and no `more_passages` |
| `related` | `reference` or `path` | `reference`, `links`, `unresolved`, `backlinks`, `shared`, `suggested`, `confirmed` |
| `classify` | `reference` or `path`; `set` with `date`, `kind`, `topics`, `tags`; `clear` with `date: true`, `kind: true`, `topics`, `tags` | `reference`, `classification` |
| `suggest` | `reference` or `path` with `topics`, `tags`, `related`; or `alias` (`topic`, `alias`) | `suggestions`, each with `id` and `suggestion` |
| `decide` | `verdict` and one target: `suggestion`; `reference` with `facet` and `value`; `pair` of two references; `alias` (`topic`, `alias`); `original` with `copy`; `reference` with the `destination` of a proposed move; `reference` with the `link` of a proposed repair | `decided` and the recorded state |
| `move` | `reference` or `path`, `destination`, optional `version` | `moved`, `reference`, `relative_path`; as a preview `destination`, `version`, `affected_links`; when performed `outcome`, `path`, `version`, `affected_links`; when stale `outcome`, `current_version` |
| `propose` | `limit` | `moves`, each with `reference`, `relative_path`, `title`, `destination`, `version`, `reason` (`facet`, `value`, `sources`) and `affected_links`; `repairs`, each as a preview of `repair`; `more` |
| `repair` | `reference` or `path`, optional `version` and `links` | `repaired`, `reference`, `relative_path`, `links`, each with `link`, `replacement` and `target`; as a preview `version`; when performed as `revise`; when stale `outcome`, `current_version` |
| `remove` | `reference` or `path`, optional `version` | `removed`, `reference`, `relative_path`; as a preview `version`, `affected_links`; when performed `outcome`, `path`, `version`, `affected_links`; when stale `outcome`, `current_version` |
| `merge` | `reference` or `path` of the document that remains; `sources`, each with `reference` or `path` and `version`; optional `version`, and `text` or `passage` | `merged`, `reference`, `sources`; as a preview `relative_path`, `version`; when performed as `revise`; when stale `outcome`, `current_version`, `proposal` |
| `split` | `key`, `reference` or `path`, `version`, `text` or `passage`; `parts`, each with the fields of `save` except `key` | As `revise`, and `parts`, each as `save` returns it; when stale, only those an interrupted attempt had saved |
| `trash` | nothing | `documents`, the latest removal first, each with `reference`, `title`, `path`, `relative_path`, `version`, `trashed_at`, `merged_into` |
| `restore` | `reference`, optional `destination` | As `save` |
| `purge` | `references` | `purged` |
| `vocabulary` | `prefix` | `topics` (`name`, `aliases`), `tags` (`name`) |
| `refresh` | nothing | `changed`, `moved`, `added`, `removed`, `unreadable`, `ambiguous`, `last_scan`, and `browse` with the response of `browse`, null when there are no pages, or an `error` when they could not be updated |
| `browse` | nothing | `folder`, the counts `written`, `unchanged` and `removed`, and `edited`, the paths left as they were |
| `embed` | optional `limit` | `embedded` and `remaining`, both in passages |
| `status` | nothing | `archive_dir`, `index_dir`, `documents`, `last_scan`, `coverage`, `retry_period_days`, and `records` with the same of each other archive |

A `destination` ending in `/` names a folder. Save then names the file
after its title, and Move keeps the file's name, as Restore does. Otherwise it names a file ending in `.md`. When Save or Revise wrote the
file but could not finish, the response also lists `remaining` steps,
each with a `step` and an error `code`; repeating the request with the
same key finishes them.
`outcome` is `applied`, `kept_separately` or `stale`. `verdict` is
`confirm`, `reject` or `undo`; `facet` is `topics`, `tags`, `date` or
`kind`. A `copy` accepts only `confirm`. A proposed move or repair accepts
only `reject` and `undo`; rejecting a move rejects its folder.

In `propose` the `limit` applies to the moves and to the repairs alike,
and `more` says that either list was cut. The `link` of a repair is the
link as `related` lists it under `unresolved`, and `links` in a request
holds such links. Without `links`, every proposed repair of the document
is meant, and a rejected one only when `links` names it. A `target` is
relative to the archive directory.

In `merge` each source in the response has a `reference` and a
`relative_path`. A preview adds its `version` and `affected_links`; a
stale merge its `current_version`; a merge performed its
`affected_links` and `trashed`, with an error `code` when that is
`false` and the source stayed where it was. That `code` is `stale` when
the source changed during the merge. The `text` or `passage` of
`merge` and `split` applies to the document named by `reference`. In
`trash` a `path` is where the file is now and a `relative_path` where it
was in the archive; `trashed_at` is null when Archive does not know.

A `heading` is the list of headings leading to a section, as a passage
returns it. A `reference` beside a `quote` names the document quoted, so
that it is left out of the results. A `mode` of `text` or `semantic`
restricts a lookup to that kind of match; without it both contribute. A
`mode` of `semantic` fails with `semantic_unavailable` when the model
cannot be used. `limit` defaults to 10, and to everything in `embed`.

In `similar` a `score` says how much wording the two share, from 0 to 1. It
is 0 when only the meaning matched.

The proposal kept for a passage that no longer fits the document holds
the `passage` object as JSON in its `text`.

`filters` holds any of `folder`, `date_from`, `date_to`, `kind`,
`topic`, `tag` and `explicit_only`. A result has `reference`,
`relative_path`, `title`, `changed`, `passages` (each a `heading` path
and an `excerpt`), `more_passages` and `reasons` (each with a `source`
of `text` or `semantic`, or `filter` when the request had no query).
`sources` gives `text` as `available` and `semantic` as `available`,
`partial` when passages wait to be embedded, or `unavailable`. The
`coverage` in `status` says `complete` instead of `available`. `cursor` is
an opaque string to pass back, or null when nothing more exists.

`classification` holds `date` and `kind`, each null or `value` with one
`source`, and `topics` and `tags`, each a list of `value` with
`sources`. A source is `explicit` for a decision, `writer` for front
matter, `caller` for a suggestion or `rule` for a match; only topics and
tags have the last two.

Each entry `refresh` lists has a `relative_path` and, unless it is
unreadable, a `reference`. For a copy that is the reference of the
original.

## Other records

`records.json` in the data directory lists the records of other secretaries
whose documents Archive
[also reads](collection.md#read-the-archive-of-another-secretary). The person
writes it:

```json
{
  "version": 1,
  "name": "work",
  "read": {
    "home": {
      "cortex": "/home/me/Shared/home/cortex",
      "archive": "/home/me/Shared/home/archive"
    }
  }
}
```

`name` is the name of the own record. Under each other name, `archive` is
the absolute path of the archive directory there. `cortex` is for Cortex.
One of them can be left out, and so can `read`. A name contains no slash and
no colon. A field not shown here makes the file invalid.

- `record` in `search`, `similar`, `read`, `related`, `vocabulary`, `embed`
  and `status` restricts the request to that record. The own name stands for
  the own archive. Any other name fails with `unknown_record`.
- In a response a `reference` is as the other archive gives it, with the name
  in `record` beside it: of each result, each entry of `related` and each
  topic and tag, and of the whole response of `read` and `related`.
- A document of another record is cited as `home/archive:<reference>`. These
  operations take that form as `reference`, and also the plain reference or
  a `path` together with `record`.
- `similar` can start from a cited document and look through another record:
  `record` then says where to look.
- `last_scan` is that of the own archive, or of the one the request is
  restricted to. `sources` covers every archive searched.
- Every other operation fails with `foreign_record` when `record` is not the
  own name, or when a reference in it cites a document of another record.

## Front matter

Archive adds the identity of a document it saves as `akasha-id`, along
with the `date` and `kind` the request supplied. In any document it also
reads `title`, `topics` and `tags`:

```markdown
---
title: First frost
date: 2026-12-12
kind: diary
tags: [frost, night sky]
---
```

Each value stays on the line of its field. A list spread over several
lines is not read. Other fields are left alone.

## Errors

A failed request gets `{"error": {"code": ..., "message": ...}}`. The
message is for people and never contains document text.

| Code | Meaning |
| --- | --- |
| `unknown_reference` | No document has this reference or path |
| `removed` | A refresh confirmed that the document was removed, or it was purged |
| `trashed` | The document is in the trash |
| `not_in_trash` | The trash holds no document with this reference |
| `ambiguous_copy` | The path is a copy carrying another document's identity, or another file carries the identity of the document to remove or restore |
| `unreadable` | The file cannot be read |
| `key_reused` | The request key was used with different input |
| `passage_missing` | The passage does not occur in the version read |
| `passage_not_unique` | The passage occurs more than once in the version read |
| `semantic_unavailable` | The embedding model is not installed or cannot be used |
| `invalid_destination` | The destination leaves the archive, passes through a link, is hidden, is not a `.md` file or, for a move or a restore, is taken |
| `malformed_request` | The request, its operation or the stream is not valid |
| `invalid_configuration` | The environment, the rules file or the list of other records is not valid |
| `foreign_record` | The change concerns another secretary's record |
| `unknown_record` | No documents are read from a record of this name |
| `unreadable_record` | The archive of the record asked for cannot be read |
| `skill_conflict` | The skill to install is already there with other content |
| `install_error` | The skill or the model could not be read, downloaded or written, or the model's files are not the expected ones |
| `storage_error`, `io_error` | Archive's own storage or the file system failed |

## Rules file

`.akasha/rules.json` in the archive directory holds local rules:

```json
{
  "tags": [{ "tag": "frost", "title_contains": "frost" }],
  "topics": [{ "topic": "Star Club", "text_contains": "observing night" }]
}
```

A rule names its value and at least one of `title_contains` and
`text_contains`; it matches when every condition it names holds,
ignoring case and character width. A field not shown here makes the file
invalid. Its matches have the source `rule`.
An invalid file stops the command with `invalid_configuration`.
