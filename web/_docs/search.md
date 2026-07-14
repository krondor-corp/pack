---
title: Search
slug: search
date: 2026-04-14
---

Search runs over the chunks Pack builds in the background, and it matches both ways at once: exact words (a function name, a phrase you remember) and meaning (concepts described differently than you're asking). The best of both is what ranks first.

## The command palette

`Cmd/Ctrl + K` anywhere (or the ⌘K button in the header). Type a query and
get ranked results with a snippet and the section they came from; `Enter`
opens the document. Prefix with `#` to search tags instead, or `/` to search
documents only. Picking a tag filters the file tree to everything carrying
it — including documents inheriting it from a tagged folder.

## Narrowing by tag

The file tree's filter box does the same tag narrowing while you browse, and
agents can combine a query with tag filters (any-of or all-of) when they
search.

## What gets indexed

Every document is chunked and embedded after each edit settles. Newly written documents become searchable within about thirty seconds.
