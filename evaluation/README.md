# Evaluating retrieval

An invented collection in English and Japanese, with the document a reader
would want for each task. `examples/evaluate.rs` files the collection in a
temporary archive, runs every task with text alone and with text and
meaning together, and prints where the wanted document came.

```sh
akasha-archive install model
cargo run --release --features local-search --example evaluate
```

## What decides

Written before the first run. The threshold and the way rankings merge may
be tuned on the tasks in the `tune` half only. The `check` half decides:

- **Verbatim.** A quoted phrase finds its document first at least as often
  as text alone does.
- **Meaning.** For questions in other words, or in the other language, the
  wanted document is among the first five for at least four tasks in five,
  and for at least three in ten more than with text alone.
- **Nothing there.** A question about something the collection does not hold
  returns at most three documents in the typical case.
- **Latency.** A lookup over thirty thousand passages answers within two
  seconds, with the model loaded from disk.

Missing one of the first two keeps text search the default. Missing one of
the others asks for another design before release.

## Results

2026-12-20, `multilingual-e5-small-int8`, least likeness 0.15. The wanted
document was among the first five for this many tasks of the `check` half:

| Task | Text alone | Text and meaning |
| --- | --- | --- |
| Verbatim | 5 of 5 | 5 of 5 |
| Other words | 1 of 10 | 10 of 10 |
| Other language | 0 of 6 | 5 of 6 |

A question about nothing in the collection typically returned one document.

The `check` half was run three times. A first least likeness of 0.2
answered 11 of the 16 questions in other words or another language, below
the bar. The `tune` half showed the cause, and 0.15 is the middle of the
range where its results stay the same. The last run followed a change of
order, also made on the `tune` half: meaning leads when the text shares only
some words of the query.

Lookups were timed on an Apple Silicon laptop, each in a new process that
also loads the model, over an invented collection of 2,000 documents and
32,000 passages. Six runs each of three searches, a comparison with a
document and one with a quote took 0.6 to 1.3 seconds, within the bar of
two. Once, right after a build, the first lookup took 2.5 seconds. Embedding that collection took about 15 minutes.
