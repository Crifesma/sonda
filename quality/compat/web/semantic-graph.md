# Oxc graph preview

Build the local preview with features local-m3,oxc-lab. Run
`quality scan . --pack react --graph` against a trusted project.
Use the reported analysis ID for `quality graph --analysis ID SYMBOL`
(file dependencies). Read the additional binding relationships from
the private graph.sqlite in the same report directory, read-only.
Do not copy it to a source tree. Example for an external agent:

```sql
SELECT r.path, r.byte, caller.name AS owner, r.role, target.name,
       target.kind, target.scope, target.byte AS declaration_byte
FROM web_refs r
JOIN web_bindings target ON target.path=r.path AND target.id=r.target
LEFT JOIN web_bindings caller ON caller.path=r.path AND caller.id=r.owner
WHERE target.name = :symbol
ORDER BY r.path, r.byte LIMIT 50;
```

Byte offsets are zero-based UTF-8. Use (path,id) within one snapshot,
not a name alone. Follow the owner as a new target for a bounded reverse
walk, tracking visited bindings. Null owners include module-level uses
and anonymous callbacks. For imports, follow the existing imports and
uses_component file edges; these are not a proof of runtime dispatch or
cross-module type identity. A component is a JSX opening use; a direct
identifier call excludes arguments and method dispatch. Nested SFC
scripts, unresolved globals and dynamic calls are not resolved here.

Use `SELECT path,byte,rule FROM web_candidates ORDER BY path,byte LIMIT 50`
for experimental review. Do not add these rows to native counts: matches
can overlap. Local single declarations, immediate overwrites and both
arms of an if/else are supported, not a full control-flow proof. Type uses
count, and React/h are conservatively retained in JSX. No removal or
automated fix is authorized by these rows.

Two additional lab signals require human review: lab/async-promise-executor
checks an async executor passed to the unresolved global Promise;
lab/review-message-origin checks a literal wildcard target on direct
window.postMessage calls. Locally shadowed globals are ignored. No
sensitive data flow is inferred; a wildcard alone is not a vulnerability.
These rows neither create nor mark native hotspots as reviewed.

## Cache and verification

The experimental build stores local facts under QUALITY_HOME in a
separate oxc-cache.sqlite, keyed by project, versioned source, tool
lockfile, relative path and bytes. Corrupt or missing entries fall back
to analysis. Graph publication still rebuilds the private SQLite
snapshot: a cache hit is not free. web_analysis.reused distinguishes
reuse from fresh parsing. The standard build neither constructs this
index nor executes the lab rules. Run the preview CLI integration
checks with EXPECT_OXC=1 and QUALITY_BIN pointing at the experimental
installation to require the extra tables and verify edits.

The installed lab replay indexed 1242 JS/TS-family files including
declarations. 126146 resolved reference occurrences: 70056 reads,
36332 direct calls, 13963 type uses, 3924 JSX component uses, 1601
writes and 270 updates. No missing target binding joins. The 4309
original file relationships are a different measure. These are local
static relationships, not a full project call graph.

## M3n.2 — partial parser substitution decision

On the four M3m.6 pinned SQLite exports, select non-declaration .ts paths
from web_analysis; exclude files containing import, fetch or axios even
in comments. Check parsed and count outgoing edges by exact path.

| Export | Plain TS | Candidates | Oxc parsed | Outgoing edges |
|---|---:|---:|---:|---:|
| Pinia | 18 | 3 | 3 | 0 |
| Zustand | 19 | 6 | 6 | 0 |
| React | 212 | 39 | 39 | 0 |
| Vue | 781 | 28 | 28 | 0 |

This only identifies an edge-neutral subset (76/1242 web inputs).
It does not establish equivalent error recovery, dynamic-import counts,
or origin positions. Skipping the base parser could hide parse errors.
Do not switch: keep Oxc optional, retain Tree-sitter for base relationships
and Vue script/template extraction. No speedup is attributed to this study.
A future adapter must compare ordered edges, symbols and all metadata,
including malformed syntax, before changing dispatch.

## M3o.2 — direct named module calls

The lab graph adds calls_function from a resolved relative named import
(including aliases) to a directly exported function with a body. It uses the
Oxc binding's direct call roles, not matching identifier text. Query incoming
file edges with impact; the callers list remains file-local. A row summarizes
a source line, not a count of calls. No package, default, namespace, re-export
or runtime dispatch inference. The standard build does not require Oxc.

## M3o.6 — installed macOS ARM verification

The four pinned public exports preserved all 4309 prior edges, native inventories,
findings, gates, hotspots and web finding multisets. Historical issue labels:
957 matches, 340 extra, 574 missed; not a graph precision metric. Oxc added
2916 calls_function edges (Pinia 51, Zustand 26, React 2405, Vue 434).
Four positive direct-call fixtures and eight negative controls passed.
These include alias, shadow, type-only, non-exported, package, reference and
method cases. Real-world recall for cross-module calls remains unknown.

A four-project .NET 10 fixture plus TSX and TS verified the chain from UI
through a named import and literal fetch to an HTTP controller, service and
domain interface. A repeat preserved it; editing the caller to only reference
the imported function removed the call, not the import. Sixteen Roslyn records
were retained. An HTTP constructor type does not prove an action called it.

Three alternating pairs on a temporary Element Plus copy, --graph, fresh
homes, then unchanged and one newline edit to the largest TS input.
Medians in ms; sampled peak MiB across each set, not hard bounds.

| Scanner | Cold | Unchanged | Edited | Peak |
|---|---:|---:|---:|---:|
| M3n | 4160.0 | 298.3 | 894.4 | 89.09 |
| M3o | 4231.9 | 280.5 | 741.3 | 81.39 |
| M3n lab | 4296.9 | 302.3 | 1017.0 | 83.83 |
| M3o lab | 4339.4 | 315.9 | 843.0 | 83.86 |

Edited medians fell 17.1% in both flavors. Cold medians rose 1.7% and
1.0%; lab unchanged rose 4.5%. An earlier set went the other way in cold
runs. Insufficient evidence to guarantee no regression. Keep graph opt-in.

One directly called symbol per export, --changed on the calling file,
4096-byte budget. Token counts use local o200k_base ordinary encoding;
not an API bill or evidence that the excerpts replace full reports.

| Export | Markdown tokens | JSON tokens | Median CLI ms (5) |
|---|---:|---:|---:|
| Pinia | 1153 | 30786 | 8.16 |
| Zustand | 492 | 48534 | 9.16 |
| React | 1044 | 232612 | 20.50 |
| Vue | 845 | 454163 | 28.66 |

## M3p.4 — named re-export chains

The Oxc lab follows explicit relative named re-exports, including renamed
exports, up to 32 visited file/name pairs. Keep the original import edge;
the call points to the final function. Cycles, multiple candidates, type-only
links and unresolved targets produce no inferred call. Star, package,
namespace and default export inference are not enabled. No extra parser.

### M3p.6 installed checks

M3o.6 to M3p: all previous web edges retained; lab calls by export
51→55, 26→26, 2405→2406 and 434→434, respectively. The extra five are
not a recall estimate. Web issue labels remain 957/340/574. Direct-call
controls: 4 positives and 8 negatives. Mixed CLI calls for Total correctly
returned the controller; changing a TS call to a reference removed its edge.

Local o200k_base measurements (Markdown / full JSON) on one selected
changed-path query per project: Pinia 1162/30785, Zustand 503/48533,
React 1051/232611 and Vue 848/454164. The token gate checks the budget
and relative size, not equivalent information content.

On the intermediate installed build (before restoring the .NET-only batch
width), three alternating Element Plus pairs gave M3o/M3p medians in ms:
standard cold 4102/4095.5, warm 271.5/271.1, edit 717.3/724.2;
lab cold 4203.7/4193.4, warm 298.8/296, edit 840.4/826.
The standard edit median rose 0.96%; no blanket non-regression claim.
