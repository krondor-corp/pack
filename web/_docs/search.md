---
title: Search
slug: search
date: 2026-04-14
---

Search runs over the chunks Pack builds in the background, and it matches both ways at once: exact words (a function name, a phrase you remember) and meaning (concepts described differently than you're asking). The best of both is what ranks first.

## The search page

`/search` opens the full search surface. Type a query, get ranked chunks with their parent documents. Click a result to open the source.

## Tag filters

Add one or more tags to narrow results to documents carrying any of them —
including tags inherited from a tagged folder. (Agents can choose all-of via
`match: "all"`.) Useful when a query is too broad.

## Command palette

`Cmd/Ctrl + K` runs the same search inline — handy for jumping to a document without leaving what you're doing.

## What gets indexed

Every document is chunked and embedded after each edit settles. Newly written documents become searchable within about thirty seconds.
