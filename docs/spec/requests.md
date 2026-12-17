# Request format

Status: Proposed

The JSON that callers write to `akasha-archive` and read back, and the
rules file people write by hand. The behaviour behind each operation is
in [calling Archive](callers.md).

## Invocation

```sh
akasha-archive <operation> < requests.json
akasha-archive install skills <dir>
```

The operation is one of `save`, `read`, `revise`, `search`, `similar`,
`related`, `classify`, `suggest`, `decide`, `move`, `vocabulary`,
`refresh` and `status`. Stdin holds JSON objects, one after another;
whitespace or newlines separate them. Empty stdin counts as one empty
object. Each object gets one response on its own line of stdout. The
exit status is zero only when every request succeeded and the stream
parsed.

`install skills <dir>` writes `<dir>/akasha-archive/SKILL.md`. It leaves
an identical file alone and refuses, without writing, when the file
there differs.

`AKASHA_DATA` names the data directory and `AKASHA_ARCHIVE` the archive
directory, as in [filing](collection.md#where-the-archive-lives). Both
must be absolute paths.

## Common fields

| Field | In | Meaning |
| --- | --- | --- |
| `key` | Requests that change the archive | Request key for retries; required by `save` |
| `reference` | Requests and responses | The document's reference |
| `path` | Requests | A path relative to the archive directory, instead of `reference` |
| `path` | Responses | The absolute path of the file |
| `relative_path` | Responses | The path relative to the archive directory |
| `version` | Requests and responses | SHA-256 of the file's bytes, in lower-case hex |
| `repeat` | Responses to requests with a key | `true` when the response repeats a stored one |

Dates are `YYYY-MM-DD`. A request field Archive does not know is ignored.

## Operations

| Operation | Request fields | Response fields |
| --- | --- | --- |
| `save` | `key`, `text`; hints `destination`, `title`, `date`, `kind`, `topics`, `tags`, `related` | `reference`, `path`, `relative_path`, `version`, `unresolved_links`, `repeat` |
| `read` | `reference` or `path`, or a proposal's reference | `reference`, `path`, `relative_path`, `title`, `text`, `version`, `changed`, `classification`, `replaced`; for a proposal `reference`, `document`, `text` |
| `revise` | `reference` or `path`, `version`, and `text` or `passage` (`old`, `new`) | `outcome`; when applied `version`, `path`, `relative_path`, `unresolved_links`; when stale `current_version`, `proposal`; when kept separately `proposal` |
| `search` | `query`, `filters`, `mode`, `limit`, `cursor` | `results`, `more`, `cursor`, `sources`, `last_scan` |
| `similar` | `reference` or `path` with optional `heading`, or `quote`; `limit`, `cursor` | As `search`; each result also has `rejected` and `score` |
| `related` | `reference` or `path` | `links`, `unresolved`, `backlinks`, `shared`, `suggested`, `confirmed` |
| `classify` | `reference` or `path`; `set` with `date`, `kind`, `topics`, `tags`; `clear` with `date: true`, `kind: true`, `topics`, `tags` | `reference`, `classification` |
| `suggest` | `reference` or `path` with `topics`, `tags`, `related`; or `alias` (`topic`, `alias`) | `suggestions`, each with `id` and `suggestion` |
| `decide` | `verdict` and one target: `suggestion`; `reference` with `facet` and `value`; `pair` of two references; `alias` (`topic`, `alias`); `original` with `copy` | `decided` and the recorded state |
| `move` | `reference` or `path`, `destination`, optional `version` | `moved`, `relative_path`, `version`, `affected_links`; when performed also `path`; when stale `outcome` and `current_version` |
| `vocabulary` | `prefix` | `topics` (`name`, `aliases`), `tags` (`name`) |
| `refresh` | nothing | `changed`, `moved`, `added`, `removed`, `unreadable`, `ambiguous`, `last_scan` |
| `status` | nothing | `archive_dir`, `index_dir`, `documents`, `last_scan`, `coverage`, `retry_period_days` |

A `destination` ending in `/` names a folder; the file keeps its name.
Otherwise it names a file ending in `.md`. When Save or Revise wrote the
file but could not finish, the response also lists `remaining` steps,
each with a `step` and an error `code`; repeating the request with the
same key finishes them.
`outcome` is `applied`, `kept_separately` or `stale`. `verdict` is
`confirm`, `reject` or `undo`; `facet` is `topics`, `tags`, `date` or
`kind`. A `mode` of `semantic` restricts a lookup to semantic search.

`filters` holds any of `folder`, `date_from`, `date_to`, `kind`,
`topic`, `tag` and `explicit_only`. A result has `reference`,
`relative_path`, `title`, `changed`, `passages` (each a `heading` path
and an `excerpt`), `more_passages` and `reasons` (each with a
`source`). `sources` gives `text` and `semantic` as `available` or
`unavailable`. `cursor` is an opaque string to pass back, or null when
nothing more exists.

`classification` holds `date` and `kind`, each null or `value` with one
`source`, and `topics` and `tags`, each a list of `value` with
`sources`. A source is `explicit`, `writer`, `caller` or `rule`.

## Errors

A failed request gets `{"error": {"code": ..., "message": ...}}`. The
message is for people and never contains document text.

| Code | Meaning |
| --- | --- |
| `unknown_reference` | No document has this reference or path |
| `removed` | The document was removed |
| `ambiguous_copy` | The path is a copy carrying another document's identity |
| `unreadable` | The file cannot be read |
| `key_reused` | The request key was used with different input |
| `passage_missing` | The passage does not occur in the version read |
| `passage_not_unique` | The passage occurs more than once in the version read |
| `semantic_unavailable` | A lookup restricted to semantic search cannot run |
| `invalid_destination` | The destination leaves the archive, passes through a link, is hidden, is not a `.md` file or is taken |
| `malformed_request` | The request, its operation or the stream is not valid |
| `invalid_configuration` | The environment or the rules file is not valid |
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
ignoring case and character width. Its matches have the source `rule`.
An invalid file stops the command with `invalid_configuration`.
