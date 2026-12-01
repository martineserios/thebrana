# Knowledge Health Review — 2026-12-01

---
date: 2026-12-01
scope: monthly knowledge health — docs/ staleness, broken links, spec-graph orphans, memory
related: ADR-016 (spec-dependency-graph), ADR-028 (ontology-v2), ADR-037 (memory-enforcement), docs/reviews/knowledge-2026-10-01.md
---

**Verdict:** Corpus is healthy and productive. Recall-bundle is now the dominant development track (ADR-099, t-3517–t-3547), with 387 commits since the October review — unusually high velocity. Three HIGH-priority standing issues carry over unactioned for the fourth consecutive month: archive false-positive links, cross-repo dimension link exclusion, and placeholder links. The spec-graph is 56 days stale and needs a refresh. No new regressions.

---

## 1. Spec-graph snapshot

| Metric | Oct 2026 | Dec 2026 | Delta |
|--------|----------|----------|-------|
| Nodes  | 641      | 657      | +16   |
| Edges  | 2,551    | 2,598    | +47   |
| Orphans | 144     | 148      | +4    |
| Generated | 2026-09-21 | 2026-10-06 | — |
| Ontology | 1.5 | 1.5 | — |

Growth is modest and consistent (+16 nodes, +47 edges). The spec-graph was last regenerated 2026-10-06 — now **56 days stale**. ADR-096 through ADR-099 were added after that date and are not reflected. **Recommend running `brana graph build`** immediately.

Orphan delta (+4) is minor. See §4 for breakdown.

---

## 2. Staleness — CARRY-OVER (mass import artifact)

392 of 502 tracked `docs/` files (78%) have a last commit date of 2026-08-31, the mass-import commit. This has been a carry-over finding since August and remains a known artifact of the migration, not a signal of content rot. The 110 files updated since Sept 1 include all active architecture docs, ADRs, feature specs, and reviews.

No net-new staleness. The most recently touched docs are:

| File | Date |
|------|------|
| `docs/architecture/features/recall-bundle.md` | 2026-10-21 |
| `docs/research/recall-bundle/gates-v1.md` | 2026-10-16 |
| `docs/research/recall-bundle/README.md` | 2026-10-14 |
| `docs/architecture/decisions/ADR-099-recall-bundle-and-usage-log.md` | 2026-10-15 |

The most stale *high-value* docs that are not recall-related:

| File | Last modified | Risk |
|------|--------------|------|
| `docs/18-lean-roadmap.md` | 2026-08-31 | Roadmap may not reflect current ADRs |
| `docs/39-architecture-redesign.md` | 2026-08-31 | Superseded by ADR-006? Verify |
| `docs/agents/issue-tracker.md` | 2026-08-31 | May conflict with current PM model |
| `docs/19-pm-system-design.md` | 2026-08-31 | May conflict with ADR-045 |

**Recommended action:** At the next `/brana:reconcile` run, verify that `18-lean-roadmap.md` reflects the two-tier ship model (ADR-060) and the recall-bundle additions (ADR-099).

---

## 3. Broken internal links — same categories as October

The link landscape is unchanged. Three root causes remain:

### 3a. Archive false positives — HIGH (carry-over, 4th month)

`docs/archive/24-roadmap-corrections.md` contributes ~241 broken links from cross-repo `dimensions/` paths that were valid at archival time. These inflate any automated count.

**Still unactioned.** Add `docs/archive/` to CI link-checker exclusion. One-line config change.

### 3b. Cross-repo dimension links — HIGH (carry-over, 4th month)

Live docs (`docs/18-lean-roadmap.md`, `docs/24-roadmap-corrections.md`, `docs/reflections/32-lifecycle.md`, and others) link to relative paths like `dimensions/XX-name.md`. These resolve to `docs/dimensions/` which does not exist — dimensions live in `brana-knowledge/` (separate clone).

Top offenders:
| File | Broken dimension links |
|------|----------------------|
| `docs/24-roadmap-corrections.md` | 83 |
| `docs/18-lean-roadmap.md` | 22 |
| `docs/reflections/32-lifecycle.md` | 12 |

**Still unactioned.** This is the fourth month. The fix is a CI exclusion for relative paths matching `dimensions/.*\.md`. Alternatively, add a header comment to the top 3 files explaining the cross-repo context.

### 3c. ADR-071 link in reflections/32-lifecycle.md

`docs/reflections/32-lifecycle.md` links to `../decisions/ADR-071-scheduler-thin-layer-over-systemd.md`. The file exists (`docs/architecture/decisions/ADR-071-scheduler-thin-layer-over-systemd.md`) — this was a false positive from the checker using the wrong resolution path. No action needed.

### 3d. archive/reflections reference

`docs/24-roadmap-corrections.md` links to `../archive/reflections/14-mastermind-architecture.md`. The file exists at `docs/archive/reflections/14-mastermind-architecture.md`. Path resolves correctly from `docs/`. No action needed.

---

## 4. Spec-graph orphans — 148 nodes (+4 from Oct)

### 4a. Roadmap orphans — ~128 (+4)

The 4-unit increase likely reflects new feature specs added for recall-bundle tasks without corresponding graph edges. Expected pattern for in-flight work.

Top orphan clusters (unchanged from October):
| Directory | Approximate count |
|-----------|-----------------|
| `docs/architecture/features/` | ~18 |
| `docs/ideas/drained/` | ~17 |
| `docs/guide/workflows/` | ~13 |
| `docs/architecture/field-notes/` | ~12 |

New since October: `recall-bundle.md`, `recall-memory-file-vectors.md`, `local-vector-recall.md`, `stacked-verdict-at-the-valve.md`, `pr-body-organ.md`, `upstream-band-pin-bump.md`, `brana-knowledge-divergence-guard.md` are all in `features/` — likely not yet wired into the graph.

**Recommended action:** After `brana graph build`, run a targeted sweep to link `features/recall-*.md` and `features/*-verdict*.md` to ADR-099 and ADR-081 respectively.

### 4b. ADR orphans — 11 (unchanged)

Same set as September and October. No new orphan ADRs added. The four new ADRs (ADR-096 through ADR-099) are presumably linked in the existing graph but won't appear until `brana graph build` refreshes.

The 11 carry-over orphans:
ADR-034, ADR-035, ADR-041, ADR-043, ADR-044, ADR-045, ADR-046, ADR-048, ADR-058, ADR-064, ADR-073.

**Recommended action:** Batch review these 11. ADR-058 (search-provider-hybrid-recall) may now have a natural citation from ADR-099 (recall-bundle) — add the edge.

### 4c. Dimension orphans — 9 (no change)

Same set as September and October. `brana-knowledge/dimensions/new-topic.md` stub remains. Low priority.

---

## 5. Placeholder links — 11 (carry-over, 4th month)

Same set. Unactioned since September. The files:
- `docs/reference/rules.md` — 2 occurrences
- `docs/ideas/drained/skill-semantic-validation.md` — 1
- `docs/guide/knowledge-system.md` — 1
- `docs/guide/workflows/spec-graph.md` — 1
- `docs/architecture/system-documentation-map.md` — 1
- `docs/architecture/testing-validation.md` — 1
- `docs/architecture/features/knowledge-architecture-v2.md` — 2
- `docs/architecture/decisions/ADR-016-spec-dependency-graph.md` — 1
- `docs/architecture/decisions/ADR-021-knowledge-architecture-v2.md` — 1

This is a 30-minute cleanup task — fill or remove each placeholder link. Four months without action suggests it should be added to the backlog explicitly.

---

## 6. Memory files — NOT AUDITABLE (remote clone)

`.claude/memory/` is not present in this remote environment. Same as all prior reviews. Memory hygiene requires a local session.

---

## 7. Activity since last review (2026-10-01)

**Volume:** ~387 commits to `dev` since Oct 1 — the highest monthly commit rate observed in any prior review. Active development on recall-bundle (t-3517 through t-3547) dominated.

**New architecture decisions:**
- ADR-096 (cockpit mods surface) — amended during t-3505
- ADR-097 (upstream band standing v1.3) — family reconciled with ADR-098
- ADR-098 (retire upstream band, install Pocock plugin) — ships Pocock v1.2.3
- ADR-099 (recall bundle and usage log) — major new subsystem; multiple amendments (t-3514, t-3516, t-3517)

**Recall-bundle milestone:** `brana recall --bundle <task-id>` shipped with typed, scoped, supersession-aware pointers. FTS + vector legs, usage log, shadow LOAD call, per-file freshness tracking, and scope hardening all landed in this window.

**No documentation regressions detected.** All major implementation tasks (t-3517, t-3536, t-3537, t-3540, t-3542, t-3543, t-3547) have corresponding doc commits.

---

## 8. MCP server failures (operational carry-over)

`brana` and `ruflo` MCP servers fail to connect in this remote session:
- `brana`: `${HOME}/.local/bin/brana-mcp` not found
- `ruflo`: `${HOME}/enter_thebrana/thebrana/system/scripts/ruflo-mcp.sh` not found

This is an environment issue (remote clone lacks local binaries), not a code defect. It prevents `brana graph build` and `ruflo` queries from running in this session. Spec-graph refresh must be done locally.

---

## Priority action list

| Priority | Finding | Action | Months unactioned |
|----------|---------|--------|------------------|
| HIGH | Spec-graph 56 days stale | `brana graph build` locally after next session | — |
| HIGH | Archive false positives (241 links) | Exclude `docs/archive/` from CI link checker | 4 |
| HIGH | Cross-repo dimension links (~290) | Add `dimensions/.*\.md` CI exclusion | 4 |
| MEDIUM | 11 placeholder links | Add cleanup task to backlog; 30-min fix | 4 |
| MEDIUM | 11 orphan ADRs (esp. ADR-058 ↔ ADR-099) | Add citation edges; ADR-058 is a quick win | 3 |
| LOW | `docs/18-lean-roadmap.md` staleness | Verify reflects two-tier model + recall-bundle | — |
| LOW | New recall feature specs not in graph | Link `features/recall-*.md` to ADR-099 after graph refresh | — |
| LOW | `brana-knowledge/dimensions/new-topic.md` | Delete or rename orphan stub | 3 |
| INFO | MCP servers `brana`/`ruflo` failing | Local env issue; not a code defect | — |
