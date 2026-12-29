# Live data on the canvas

Ask Agentix to connect blocks by ID. For example, try “Make a sales table for January through March. Add a bar chart of sales and a total that update when I edit the table.” Once the links exist, edits recalculate locally without another chat request.

## One source, three views

This example uses sample data. The chart and the total read the same editable rows. The note reads the total.

```xml
<block id="sales" type="grid" title="Sample sales">
{"columns":[{"id":"month","label":"Month"},{"id":"sales","label":"Sales","type":"number"}],"rows":[{"month":"Jan","sales":40},{"month":"Feb","sales":25},{"month":"Mar","sales":50}]}
</block>
<block id="history" type="chart" title="Monthly sales" width="half">
{"kind":"bar","x":{"$ref":"sales.rows.*.month"},"series":[{"name":"Sales","data":{"$ref":"sales.rows.*.sales"}}]}
</block>
<block id="summary" type="stats" width="half">
{"items":[{"label":"Total sales","value":{"$sum":{"$ref":"sales.rows.*.sales"}}}]}
</block>
<block id="note" type="text">
The quarter closed with **{{summary.items.0.value}}** sales.
</block>
```

Changing the February cell from 25 to 30 increases the middle bar and changes the total from 115 to 120.

## Paths and calculations

Use the following objects wherever a JSON block expects a value. A reference can supply a number, string, Boolean, array or entire object. A dot separates path segments, and array indices start at zero. Use IDs and field names without dots.

| Expression | Result |
| --- | --- |
| `{"$ref":"sales.rows.0.sales"}` | First sales cell |
| `{"$ref":"sales.rows.*.sales"}` | All sales values in row order, including gaps |
| `{"$ref":"sales.rows.3.sales","fallback":0}` | Fourth sales cell or zero if missing |
| `{"$avg":{"$ref":"sales.rows.*.sales"}}` | Average of the nonempty values |
| `{"$count":{"$ref":"sales.rows"}}` | Number of rows |
| `{"$range":[0,10,2]}` | `[0,2,4,6,8]` |
| `{"$expr":"round(n*1.1)","vars":{"n":{"$ref":"sales.rows.*.sales"}}}` | Each sales figure increased by 10% and rounded |

Use `$sum`, `$avg`, `$min` and `$max` on numeric arrays. They ignore JSON nulls. `$count` counts all elements. For a range, supply the start, excluded end and optional step. The default step is one.

Formulas accept the arithmetic and math functions used by function charts. Bind names in `vars`. Scalar values apply to each element of a vector. When multiple variables are arrays, they must have equal length. For example, this expression gives the revenue for each row in a grid with `units` and `price` fields.

```json
{
  "$expr": "units * price",
  "vars": {
    "units": {"$ref": "orders.rows.*.units"},
    "price": {"$ref": "orders.rows.*.price"}
  }
}
```

References may point to other calculated fields, including fields in the same block. In Markdown use `{{block-id.path}}` for numbers, strings and Booleans. String values appear as plain text. An unresolved Markdown placeholder stays visible.

## Limits

Agentix keeps the original formulas in the canvas. Missing references, cycles, invalid formulas and nonfinite numbers produce nulls in the display data. Add a `fallback` field to supply an alternative. An invalid element of a series becomes a gap.

Formula evaluation runs in a bounded math interpreter with no filesystem, network or process functions. A formula accepts up to 64 variables and 1,000 bytes. Ranges and vector calculations support up to 10,000 elements. Linked JSON sources are limited to 1 MiB per block. Paths accept up to 512 bytes, and evaluation stops at 32 levels of nesting. A shared budget caps parsing work and expanded data on each update. If the budget runs out, the affected block and subsequent blocks retain their raw input to avoid showing partial totals.
