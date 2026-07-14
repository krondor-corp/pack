# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## v0.2.0 (2026-07-14)

### Chore

 - <csr-id-1af48469b60349f3444df85887020504702365cc/> bump version to 0.2.0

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

 - 8 commits contributed to the release.
 - 4 commits were understood as [conventional](https://www.conventionalcommits.org).
 - 0 issues like '(#ID)' were seen in commit messages

### Commit Details

<csr-read-only-do-not-edit/>

<details><summary>view details</summary>

 * **Uncategorized**
    - Bump version to 0.2.0 ([`1af4846`](https://github.com/krondor-corp/pack/commit/1af48469b60349f3444df85887020504702365cc))
    - CLI defaults to the production app endpoint ([`299f6e0`](https://github.com/krondor-corp/pack/commit/299f6e034fbbea2718b18cc44e6dcf3634a64520))
    - Merge pull request #18 from krondor-corp/experiment/consistent-tag-ui ([`2ebb1a1`](https://github.com/krondor-corp/pack/commit/2ebb1a1a4bb33b1e802aa5178ebb2040c0893fb4))
    - Nest commands under subject groups; drop ping for auth+whoami ([`df9d89f`](https://github.com/krondor-corp/pack/commit/df9d89f6e8d2f3340ca0410b98c810fb1b552d75))
    - CLI call_typed derives method name from the Method contract ([`d6a4c8d`](https://github.com/krondor-corp/pack/commit/d6a4c8db8fe8a7fcf80826fe3658eeb037845ac4))
    - The input struct IS the Method ([`d52453c`](https://github.com/krondor-corp/pack/commit/d52453ce1f7e0146dc9904920bd9a5547ac95e25))
    - One file per op (NAME + Input + Output) ([`8040681`](https://github.com/krondor-corp/pack/commit/8040681313633d1044470049a6d8fdd87cbc86cc))
    - Tag system overhaul, folder-tag inheritance, and WASM island beachhead ([`93e343e`](https://github.com/krondor-corp/pack/commit/93e343e7225a3f9c5003d166274a069002d33bac))
</details>

