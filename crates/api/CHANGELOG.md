# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## v0.2.0 (2026-07-15)

### Chore

 - <csr-id-3ae26ce80b7a2ce16fc7f4384c5d3a77454c2aa9/> bump version to 0.2.0

### Other

 - <csr-id-df9d89f6e8d2f3340ca0410b98c810fb1b552d75/> nest commands under subject groups; drop ping for auth+whoami
   Commands now group by subject, mirroring the API layout:
     pack auth {login, whoami}   pack fs {ls,cat,stat,find-by-tags,write,edit,rm}
     pack tags {list, set}       pack search    pack version
   Each group is a command_enum! whose generated enum is itself an Op, nested
   under the top-level via #[command(subcommand)].
   
   Ping is gone — replaced by a real whoami procedure (pack_api::auth::whoami,
   procedures/auth/whoami.rs, in the MCP catalogue) returning email/name/
   is_admin/approved from the authenticated caller. login moves under auth.
   
   ui module rewritten to jig's shape: split into ui/{colors,output} with a
   global --plain flag (no color/symbols for scripts); no new deps (colored
   only), all helpers used.
 - <csr-id-d52453ce1f7e0146dc9904920bd9a5547ac95e25/> the input struct IS the Method
   Dropped the marker indirection: each op's params struct implements
   Method directly (NAME + Output), so the contract is one type —
   `FsCat { path }` — and clients call it as such
   (`call(&SetTags { path, tags })`). The server's Procedure implements on
   the same type with `run(self, ctx)` consuming the params; name(),
   associated Input types, and all 13 output_schema overrides are gone
   (schema now defaults from Method::Output). The registry stores a
   zero-sized Shim<P> per op since instances are per-call inputs.
 - <csr-id-2fab6bdc4d55cf6a96e47b7a77b8afae85edc2fa/> Method trait — the op contract lives with the shapes
   Each op file now defines a marker type implementing pack_api::Method
   (NAME + Input + Output as one compile-time contract). The server's
   Procedure trait extends Method — it adds only execution and agent-facing
   metadata (description, input schema, run), and implements directly on
   the api markers; name()/assoc types are gone from the server layer. The
   WASM islands gain a typed client: call::<SetTags>(&SetTagsInput{..})
   replaces string-method + hand-rolled JSON + manual parsing.
 - <csr-id-8040681313633d1044470049a6d8fdd87cbc86cc/> one file per op (NAME + Input + Output)
   The api crate now mirrors the server's subject layout — fs/{ls,cat,stat,
   find_by_tags,write,edit,rm}, tags/{list,get,create,set},
   search/documents, ping — each file carrying the op's wire NAME const and
   its Input/Output shapes. method.rs is gone; server, CLI, and islands
   reference pack_api::<subject>::<op>::NAME. Shared row shapes
   (NodeSummary, TagSummary) and the tag-UI constants stay on the subject
   modules, which re-export their ops' types so existing imports hold.

### Commit Statistics

<csr-read-only-do-not-edit/>

 - 11 commits contributed to the release.
 - 5 commits were understood as [conventional](https://www.conventionalcommits.org).
 - 0 issues like '(#ID)' were seen in commit messages

### Commit Details

<csr-read-only-do-not-edit/>

<details><summary>view details</summary>

 * **Uncategorized**
    - Bump version to 0.2.0 ([`3ae26ce`](https://github.com/krondor-corp/pack/commit/3ae26ce80b7a2ce16fc7f4384c5d3a77454c2aa9))
    - Merge pull request #18 from krondor-corp/experiment/consistent-tag-ui ([`2ebb1a1`](https://github.com/krondor-corp/pack/commit/2ebb1a1a4bb33b1e802aa5178ebb2040c0893fb4))
    - Nest commands under subject groups; drop ping for auth+whoami ([`df9d89f`](https://github.com/krondor-corp/pack/commit/df9d89f6e8d2f3340ca0410b98c810fb1b552d75))
    - Document locking: locked_at freezes a document end to end ([`1b19f8f`](https://github.com/krondor-corp/pack/commit/1b19f8f1d0d2fabc027860970f8cb8a0400ce835))
    - The input struct IS the Method ([`d52453c`](https://github.com/krondor-corp/pack/commit/d52453ce1f7e0146dc9904920bd9a5547ac95e25))
    - Method trait — the op contract lives with the shapes ([`2fab6bd`](https://github.com/krondor-corp/pack/commit/2fab6bdc4d55cf6a96e47b7a77b8afae85edc2fa))
    - One file per op (NAME + Input + Output) ([`8040681`](https://github.com/krondor-corp/pack/commit/8040681313633d1044470049a6d8fdd87cbc86cc))
    - Wire names single-sourced in pack-api::method ([`38e2bc8`](https://github.com/krondor-corp/pack/commit/38e2bc8379a4f5870ca5f7524219178787e08607))
    - Review fixes: tag correctness, perf, dead code; docs pass ([`b164c7f`](https://github.com/krondor-corp/pack/commit/b164c7fe2f1f07ff1a2a0f993035a5209fac3640))
    - Tag picker: colored chips + create-tag modal ([`23d9bcd`](https://github.com/krondor-corp/pack/commit/23d9bcd539b09d1accf102d7f1d5f9918b24de2b))
    - Tag system overhaul, folder-tag inheritance, and WASM island beachhead ([`93e343e`](https://github.com/krondor-corp/pack/commit/93e343e7225a3f9c5003d166274a069002d33bac))
</details>

