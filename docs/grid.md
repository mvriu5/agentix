### Grid and comparison

- `grid` uses object rows and up to 24 columns. Each column is an ID string or `{"id":"qty","label":"Quantity","type":"number"}`. Use strings for text, JSON numbers for numbers and booleans for switches. Set `editable:false` on a column or the whole grid to lock it. Formula and reference cells are read-only. Users can edit cells, filter text, click a heading to sort, and page through eight rows at a time. Optional state keys are `filter`, `sort:{"by":"qty","desc":true}` and zero-based `page`. Row references always use the original order.

```json
{"columns":["item","qty","price","total"],"rows":[{"item":"Tea","qty":3,"price":4,"total":{"$expr":"q*p","vars":{"q":{"$ref":"sales.rows.0.qty"},"p":{"$ref":"sales.rows.0.price"}}}}]}
```

Use the block ID `sales` for that example. A stats value can sum its totals using `{"$sum":{"$ref":"sales.rows.*.total"}}`.

- `comparison` compares 2–12 options and 1–100 criteria. Each option is a string or `{"label":"Plus","subtitle":"Monthly"}`. Values follow option order. Clicking a heading sets or clears the zero-based `selected` index. The filter toggles `differencesOnly`.

```json
{"options":["Basic","Plus"],"rows":[{"label":"Price","values":[12,24]},{"label":"Support","values":[true,true]}],"selected":0,"differencesOnly":false}
```
