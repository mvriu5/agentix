## Planning blocks

Use a JSON object in each block. Prefer full width for Kanban. Keep the order and user edits when updating a plan.

- `kanban` — `{"columns":["To do","Doing","Done"],"cards":[{"title":"Test the app","column":0,"owner":"Sam","due":"2026-03-12","detail":"Check keyboard shortcuts"}]}`. Columns are strings (1–12). Each card has a title and zero-based column. Owner, due and detail are optional. Drag a card or click its arrows to update the column without changing its array index. Up to 256 cards.
- `calendar` — `{"month":"2026-03","events":[{"date":"2026-03-12","time":"09:30","title":"Review","detail":"Meet in room 2"}]}`. Use YYYY-MM and YYYY-MM-DD. Time and detail are optional. Arrows change month. Clicking a day sets `selected` to an ISO date and filters the agenda. Click again to clear. Up to 512 events.
- `timeline` — `{"items":[{"date":"Q1","title":"Prototype","detail":"First trial","done":true},{"date":"Q2","title":"Release"}],"expanded":0}`. Items stay in given order. Date, detail and done are optional. Click a title to expand its detail or a marker to toggle done. `expanded` is a zero-based index or null. Up to 256 milestones.
