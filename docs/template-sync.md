# Template history

Usenaut adopted the `new-project` template at `735d1cc` on 2026-12-09.
See [the original plan](specs/harness-sync.md).

On 2026-12-23 the owner chose Seshat for both clients. We retired the template’s
skills, roles, task files, decision registry and finding counts. Seshat tracks
tasks in the clone and shares specs, results, findings and controls through Git.
A review round in the old ledger does not establish a distinct mistake under a
written rule. The owner chose to start with no findings and retain the Rust tests.
The old rule about naming the generated view ended with that view.

The last pre-migration tree is `db3d21a6dddfe173caa535a7bad79749fda04f2a`.
Use `git show db3d21a:docs/template-sync.md` for earlier template changes and
`git ls-tree -r db3d21a docs/ledger` for the old records. Earlier specs and
preferences describe the tools in use at the time. Follow [AGENTS.md](../AGENTS.md)
for current commands. The preference files and their checks, release tools,
Rust red proof and mutation checks remain project tools.
