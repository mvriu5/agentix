### Mind maps and flowcharts

Use full width for diagrams. Give each node a stable, unique string id, short label and optional detail. Click a node to highlight its links and show its full label and detail. The selected id is stored in `selected`. Both diagrams lay out up to 128 nodes automatically.

- `mindmap` branches from left to right. Set each non-root node's `parent` to its parent id. No cycles. Branch buttons toggle the ids in `collapsed`, hiding descendants without deleting them.

```json
{"nodes":[{"id":"site","label":"Website"},{"id":"ui","parent":"site","label":"Design"},{"id":"flow","parent":"ui","label":"Navigation"},{"id":"app","parent":"site","label":"Development"}],"collapsed":[]}
```

- `flowchart` runs top to bottom with up to 256 directed edges. Each edge has `from`, `to` and an optional short `label`. Nodes can use `shape` set to `decision` or `terminal`. Loops are allowed.

```json
{"nodes":[{"id":"test","label":"Tests pass?","shape":"decision"},{"id":"ship","label":"Release","shape":"terminal"},{"id":"fix","label":"Fix issues","detail":"Review the failed checks."}],"edges":[{"from":"test","to":"ship","label":"Yes"},{"from":"test","to":"fix","label":"No"},{"from":"fix","to":"test"}]}
```
