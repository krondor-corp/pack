---
name: write-skill
description: Write a new skill into the user's pack, or fix one that is not being served. Use when the user asks to make a skill, a slash command or a reusable prompt, says "turn this into a skill", or when you have just worked out a repeatable procedure worth keeping for next time.
---

# Writing a skill

A skill is a short guide that teaches an agent one kind of task. Pack serves
each of the user's skills to their agents as an MCP prompt, which clients
show as a slash command. You add one by writing a document; there is no
other step.

## When to write one

Write a skill when a procedure is **repeatable and generic**: the same steps
would be right next month, in another project. A one-off fix, or how one
repo is set up, is a note, not a skill.

Before writing, call `list_skills`. If a skill already covers the task,
improve it with the document tools; don't add a second.

## The document

Create a document named `<name>.skill.md`, in whatever folder suits it
(`/travel/trip-note.skill.md`). The extension is what makes it a skill.

```markdown
---
name: <name>
description: <what it does, and when to use it>
---

# <Title>

<the instructions>
```

- `name` is lowercase letters, digits and single hyphens, at most 64
  characters. It is the slash command, so keep it short and make it say
  what the skill does. Name the file after it.
- `description` is what an agent reads to decide whether the skill fits a
  request, so say when to use it, in the words a request would use. At
  most 1024 characters.
- The body is instructions, not an essay: the steps in order, the checks
  to make, the mistakes to avoid. Write it for an agent that knows nothing
  about the conversation you are in.
- A skill takes no arguments. If it needs something from the user (a
  title, a date), tell the agent to ask for it.

## Check it

After writing, call `list_skills` and find the document by its `path`. An
entry with no `problem` is being served. Otherwise `problem` says what to
fix:

- Something is missing or malformed in the frontmatter: fix the document.
- Another skill has the name: a name belongs to Pack's built-in skill of
  that name, else to the oldest of the user's documents that claims it.
  Pick a different name; don't rename the other skill.

Tell the user the skill's name and path. Their client picks up a new skill
the next time it lists prompts, which is usually when it reconnects.
