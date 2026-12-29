# Canvas layout

The incoming canvas gives viewport and block frame as left,top,right,bottom in canvas pixels. x,y,w mark a manual pin. group names a group, connects lists outgoing visual links. Prefer automatic layout for new blocks. Use these standalone tags to change existing layout without rewriting content. ids is an ordered comma-separated list, * for all, or @name for a group.

<layout action="move" ids="notes" anchor="chart" side="right" gap="32"/>
<layout action="move" ids="a,b" x="80" y="120"/>
<layout action="resize" ids="chart" factor="2"/>
<layout action="align" ids="chart,notes" edge="top"/>
<layout action="dashboard" ids="*" columns="2"/>
<layout action="group" ids="a,b" name="finance"/>
<layout action="ungroup" ids="@finance"/>
<layout action="connect" ids="a" to="b"/>
<layout action="disconnect" ids="a" to="b"/>
<layout action="duplicate" ids="chart" new="variant"/>
<layout action="unpin" ids="chart"/>

Move preserves offsets between targets. Side and edge accept left/right/top/bottom. Align uses the first target as reference. Resize accepts w in pixels instead of factor. Height follows content. Dashboard fits equal columns to the viewport. Duplicate creates a copy to the right. Unpin restores automatic placement. Connections are visual arrows. Use data references for live values.
