# Akasha Archive

Akasha Archive keeps finished writing readable and easy to find.

## How it is built

- **Test first.** Red → green → refactor. Write the failing test before the
  code that makes it pass.
- **Each layer holds one thing.** Put a fact in the one layer that owns it,
  and nowhere else.

  | Layer | Holds |
  | --- | --- |
  | `docs/concept.md` | what this is and for whom |
  | `docs/adr/` | one decision and why it was made |
  | `docs/spec/` | the behaviour users and other components can rely on |
  | Tests | the details that pin the behaviour down: rules, boundaries, tables |
  | Code | how it is done |
  | Commits | why a change was made |
  | Comments | why it is not done another way |

  Before writing, fixing or reviewing a record, read `docs/adr/README.md`;
  before writing, fixing or reviewing a spec, read `docs/spec/README.md`.
  Follow their writing order.
- **Dependencies are current.** Before adding or bumping one, look up its
  latest release in the registry. Do not copy a version from memory or from
  another repository.

## Quality gate

Run `just ci` before reporting a change as done. CI runs the same recipe.
When docs change, check links and review all examples for private data. Use
invented examples only.

## Layout


| Path | What lives there |
| --- | --- |
| `docs/` | concept, design questions, ADRs, specs and the release procedure |
| `src/` | the library and the `akasha-archive` command |
| `tests/` | behaviour tests for the library and the command |
| `evaluation/`, `examples/` | the invented collection and the runner that judge retrieval |
| `notices/` | licences of the inference runtime the command links |
| `skills/` | the agent skill, carried by the plugin and written by `install skills` |
| `hooks/` | the reminder to save that the plugin runs in Claude Code |
| `.claude-plugin/` | the marketplace Claude Code and Codex read, whose one plugin is this repository |
| `scripts/` | packaging, signing and version stamping used by `just` and the release |
| `.github/` | CI workflows |

## Language

- README, docs and commit messages: English
- Code comments, log and error messages: English

## Commits

Scoped Commits:

```
<scope>: <description>

<why this change is needed>
```

- The scope names where the change is, from the table below. Several scopes
  are joined with `, `; a change across the whole tree uses `treewide`.
- The description starts in lower case, has no trailing period, and stays
  within 72 characters.
- The body explains why. The code shows how; the tests show what.
- A release commit is `release: vX.Y.Z`.
- A breaking change says so in the body and carries a `BREAKING CHANGE:`
  trailer.


| Scope | Covers |
| --- | --- |
| `adr` | `docs/adr/` |
| `spec` | `docs/spec/` |
| `docs` | README, concept, design questions and writing conventions |
| `archive` | `src/`, `tests/`, `evaluation/`, `examples/` |
| `skills` | `skills/`, `hooks/`, `.claude-plugin/` |
| `build` | `Cargo.toml`, `flake.nix`, `justfile`, toolchain |
| `ci` | `.github/workflows/ci.yml` |
| `release` | `.github/workflows/release.yml`, `scripts/`, `notices/`, `docs/release.md` |
