# Form controls

Create a `form` block with an ordered `fields` array and a `values` object. Give each field a unique, stable ID. Initialize all values that another block reads.

```xml
<block id="plan" type="form" title="Team plan" width="half">
{
  "fields": [
    {"id":"project","type":"text","label":"Project","placeholder":"Name"},
    {"id":"rate","type":"number","label":"Daily rate","min":0},
    {"id":"days","type":"slider","label":"Working days","min":1,"max":30,"step":1},
    {"id":"location","type":"select","label":"Location","options":["Remote","On site"]},
    {"id":"support","type":"toggle","label":"Include support"},
    {"id":"reset","type":"button","label":"Restore standard plan","set":{"rate":450,"days":5,"support":false}}
  ],
  "values":{"project":"Prototype","rate":450,"days":5,"location":"Remote","support":false}
}
</block>
```

In another JSON block, use `{"$ref":"plan.values.days"}` where a number is expected. In Markdown use `{{plan.values.project}}`. Edits propagate locally. Keep a linked field's ID when editing the form through chat.

Numeric controls accept optional `min` and `max`. Text entry accepts decimal points and commas. Invalid intermediate input stays in the editor until it is corrected or focus leaves the field. Sliders also accept `step` and a display-only `unit`. Select options can be scalars or objects such as `{"label":"Annual","value":12}`. Buttons set one or more local values using `set`, or a single `target` and `value`. A button cannot run code or make a network request.

Use at most 128 fields per form and 256 options per select.
