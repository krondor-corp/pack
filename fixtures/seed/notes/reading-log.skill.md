---
name: reading-log
description: Add a finished book or essay to the reading log. Use when the user says they finished reading something, or asks to log a book.
published: true
---

# reading-log

Add an entry to `/reading-log-2026.md`.

1. Read the log with `get_document` to see the format the entries use.
2. Ask for anything missing: the title, the author, and one line on what
   stayed with them. Don't invent an opinion.
3. Add the entry with `insert_document_content` at the end of the document,
   matching the existing entries.
4. Say what you added and where.
