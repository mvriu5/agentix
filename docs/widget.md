### Custom widgets and code preview

Use `type="widget"` for a small interactive tool. Its source is declarative JSON. The user can switch between the live view and the original JSON without changing the state. Only the listed nodes and arithmetic are available. Never supply JavaScript, HTML, shell commands or external resources.

The root has a `state` object and one `ui` node. Use short names such as `qty` for state fields. Other blocks can read a field with `{"$ref":"order.state.qty"}`.

- Layout nodes `column`, `row` and `card` take a `children` array. Use `divider` for a subtle rule.
- `text`, `metric` and `progress` accept a literal `value`, a state key in `bind` or a numeric formula in `expr`. Expressions read numeric and boolean state fields by name. Add `label`, `prefix` or `suffix` to a metric. Progress uses `max` (default 100). A `sparkline` takes a numeric `values` array or a state array via `bind`.
- `button` writes its `value` or computed `expr` into the state key named by `bind`. Include a `label` and optionally `primary:true`. A `toggle` flips a boolean. A `keypad` edits an arithmetic expression and writes a number when the user presses =.
- Keep each widget under 96 nodes and 8 levels of nesting. A keypad costs 21 nodes. Use at most 64 state fields.
- A `canvas` node draws a `shapes` array. Use `type`, `x` and `y` plus `r` in pixels for a dot, `x2,y2` for a line, `w,h` for a box or `value` for text. Coordinates are percentages from 0 to 100. Each shape costs one node. Numbers may be formulas using state fields and time `t` in seconds. Set root `duration` (up to 60 seconds) to enable playback.

```json
{"state":{"speed":8},"duration":10,"ui":{"type":"canvas","shapes":[{"type":"line","x":10,"y":50,"x2":90,"y2":50},{"type":"dot","x":"10+t*speed","y":"50+20*sin(t)","r":8}]}}
```

Interactive calculator

```json
{"state":{"result":0},"ui":{"type":"keypad","bind":"result"}}
```

Order total with a quantity control and optional shipping

```json
{
  "state": {"qty": 1, "price": 14, "shipping": false},
  "ui": {"type":"column","children":[
    {"type":"metric","label":"Total","expr":"qty * price + shipping * 5","prefix":"$"},
    {"type":"progress","expr":"qty","max":10},
    {"type":"row","children":[
      {"type":"button","label":"−","bind":"qty","expr":"max(0,qty-1)"},
      {"type":"metric","bind":"qty"},
      {"type":"button","label":"+","bind":"qty","expr":"min(10,qty+1)","primary":true}
    ]},
    {"type":"toggle","label":"Ship to my address","bind":"shipping"}
  ]}
}
```
