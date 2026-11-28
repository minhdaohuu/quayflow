# The Quayflow wiki: schema

This folder is the project's knowledge base, kept by Claude in the way of the
[llm-wiki pattern](https://gist.github.com/karpathy/442a6bf555914893e9891c11519de94f): knowledge is
compiled once into linked pages and kept current, instead of being worked out again from the code
and the docs in every session. People direct the work and decide; Claude writes and maintains the pages.

## Three layers

| Layer | Where | Who changes it |
|---|---|---|
| **Sources** | The code and tests (the ground truth), `CHANGELOG.md`, git history, and the dated records in `wiki/raw/` | Code changes as usual. A record in `raw/` is written once and never edited: a later record corrects an earlier one |
| **Wiki pages** | `wiki/concepts/`, `wiki/components/`, `wiki/facts/`, `wiki/lessons/` | Claude, during ingest and lint |
| **Published docs** | `README.md`, `docs/*.md`, `CONTRIBUTING.md`, `SECURITY.md`, `mod/quayflow/README.md` | As before (`docs-sync` skill). They are outputs for users and contributors. Their paths stay where they are: released binaries and the release workflow link to them |

The wiki never replaces a published doc and never copies one. A page explains, connects and
records *why*; it links to the doc section or the code that holds the detail.

## Pages

- `concepts/`: one idea each (freshness, switching, recovery, groups and modes, weekly balancing, logins and refresh). What it means, the rules that hold, where the code is, how it can go wrong.
- `components/`: one per area of the code (engine, policy, adapter, core crates, CLI and installers, Mod, CI and release). What it owns, its risks, and its folder `CLAUDE.md` (the rules stay there; the page links them).
- `facts/`: observed behavior of things outside the repository (Claude Code, the usage endpoint), with the version it was observed on.
- `lessons/`: bug classes that tests and reviews missed, why, and the kind of test that now catches each.
- `raw/`: dated records, named `YYYY-MM-DD-<topic>.md`, in `raw/reviews/` and `raw/decisions/`, for sources that have no other home. A source already recorded in the repository is not copied: real-login results live in `docs/acceptance.md` (the `real-test` skill), releases in `CHANGELOG.md`; ingest them by updating the pages and linking the record.

Every page starts with frontmatter:

```yaml
---
summary: one line, the same as its line in index.md
sources: [crates/qf-policy/src/lib.rs, docs/user-guide.md, wiki/raw/decisions/2026-11-25-weekly-balancing.md]
updated: 2026-11-28
---
```

Then a `# Title`, short sections, and a `## See also` list. Link with relative Markdown links, from
a page in `concepts/` for example to `../concepts/freshness.md` or `../../crates/qf-policy/src/lib.rs`,
so `tests/docs/check-docs.py` checks every one. Name code by file and function; never quote line numbers,
which go stale. Write as the user guide does: plain, short sentences, the project's terms
(environment, lane, group, Suggest/Manual/Automatic, live account). No secrets, account labels or
personal data: name accounts as A, B, C.

## index.md and log.md

- `index.md` lists every page under its category with its one-line summary. `check-docs.py` fails
  when a page is missing from the index or the index names a missing page. Read it first when answering a question.
- `log.md` is append-only, newest last. Each entry starts `## [YYYY-MM-DD] <operation> | <subject>`
  (operations: ingest, query, lint), then one to five lines: what was read, which pages changed.
  `grep "^## \[" wiki/log.md | tail -5` shows the recent work.

## Operations (the `wiki` skill)

- **Ingest** a source: a review, a real-test result, a decision, a release, a bug fix whose cause
  matters, a new Claude Code version's observed behavior. Write the record in `raw/` when it is not
  already in the repository, update every page it touches (often several), add new pages to the
  index, append to the log. A contradiction with a page is resolved against the code; say so in the
  log, never silently.
- **Query**: answer from the index and pages first, then the sources, with links. An answer worth
  keeping becomes a page (or part of one) and a log entry.
- **Lint**: check pages against their `sources` (code renamed or removed, behavior changed, a
  newer record), find orphans, missing concepts and missing links, and pages that copy a doc instead
  of linking it. Fix what is clear; list what needs a decision. Run before a release.

## Rules

- The code wins. When a page and the code disagree, fix the page (or report a bug) and log it.
- A rule that must hold while coding lives in the folder `CLAUDE.md` of that code, not only here.
- Docs name all three platforms (Windows, Linux, macOS) and say a version, never "the next release".
