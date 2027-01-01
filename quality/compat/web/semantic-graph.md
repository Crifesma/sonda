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
