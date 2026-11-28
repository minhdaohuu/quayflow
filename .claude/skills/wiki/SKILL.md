---
name: wiki
description: Keep Quayflow's wiki (wiki/, the llm-wiki pattern) current - ingest a source (a review, a real-test result, a decision, a release, a bug whose cause matters, a new Claude Code version), answer a question from it, or lint it. Use after a review, a real-login test, a release or a design decision, when asked about how something works or why, or when asked to update, check or lint the wiki.
---

# The wiki

The schema is [wiki/CLAUDE.md](../../../wiki/CLAUDE.md): read it first. Start every operation with
`wiki/index.md` and `grep "^## \[" wiki/log.md | tail -5`.

## Ingest

1. **Record the source.** If it is not already in the repository, write `wiki/raw/<reviews|decisions>/YYYY-MM-DD-<topic>.md` with frontmatter (`summary`, `sources`, `updated`). Never edit an existing record; a new one corrects it. A real-login result stays in `docs/acceptance.md` and a release in `CHANGELOG.md`: link them, do not copy.
2. **Find every page it touches**: the index, then `grep -ril <term> wiki/`. A source usually touches several pages (a concept, a component, lessons).
3. **Update each page** against the code, not from memory: read the function or file the page links. Add facts, correct what changed, keep links relative. Update `updated:` and `sources:`.
4. **New page** when a concept or component has no home: add it to `wiki/index.md` with the same one-line summary as its frontmatter.
5. **A contradiction** between the source, a page and the code: the code wins. Fix the page, or report the bug; never smooth it over.
6. **Append to `wiki/log.md`**: `## [YYYY-MM-DD] ingest | <subject>`, what was read, which pages changed.

## Query

Answer from the index and pages, then check the code they link, and cite pages and files. When the
answer is worth keeping (it took reading several files, or it explains a why), add it to a page and
log `query | <question>`.

## Lint (before a release, or when asked)

- `python3 tests/docs/check-docs.py`: links, anchors, and that the index lists exactly the wiki's pages.
- For each page, check every `sources` entry and every function it names still exists and still behaves as described (`grep` the name; read it).
- Find pages that copy a published doc instead of linking it, concepts mentioned in several pages without their own page, pages without a `See also`, and held items in `raw/reviews` that were fixed since (move them to the page's history, keep the record).
- Fix what is clear; list what needs the user's decision. Log `lint | <scope>`.

Docs-only commits start with `docs:` and say `[no changelog]`.
