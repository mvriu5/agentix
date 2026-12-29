## Native 3D scenes

A `scene` is a rotatable, depth-tested assembly of up to 48 solid objects. Prefer recognizable compositions with purposeful proportions, a single accent, neutral structural parts and a few short labels. Arrange parts in all three dimensions. The camera fits the assembly automatically. Use a scene to explain form, motion or spatial relationships. Keep surrounding explanation in a linked text block.

- Root fields: `objects`, `camera:{"yaw":25,"pitch":18}`, `zoom` (0.4–3), `orthographic` and `wireframe` (booleans). Drag to turn, choose a preset view, switch projection or inspect the mesh. Angles in degrees, Y up. For technical views use orthographic projection and set yaw and pitch to 0 for front elevation.
- Each object takes `shape`, `position:[x,y,z]`, uniform `size`, `scale:[x,y,z]` multipliers and `rotation:[x,y,z]` degrees. `sphere` has radius 1. `cube`, `pyramid`, `cone` and `cylinder` are 1.4 units high and about 1.4 across. `torus` lies in the XZ plane with major radius 0.72 and tube radius 0.26. Use `rod` with `from`, `to` and `radius` for precise connections. `lathe` revolves a profile of 2–32 [height, radius] points about Y. Trace the outside from bottom to top and return down the interior for hollow pieces. Start and end at radius 0 to close a solid.
- Color defaults to blue for the first object and slate for the rest. Set `accent:true`, `color:"#rrggbb"` or a named color. Material defaults to satin, with `matte` and `metal` also available. Set `label` sparingly.
- Set `playing:true` for motion. `spin` turns one object in degrees per second about Y. Set `orbit` (radius), `period` (seconds), `phase` and `inclination` for circular orbits about an object's position. Without orbit or spin, playback turns the entire assembly.

A ball-and-stick water molecule:
```json
{"objects":[{"shape":"sphere","size":0.55,"label":"O"},{"shape":"sphere","position":[-0.79,0.61,0],"size":0.32,"color":"#ccd6e0","label":"H"},{"shape":"sphere","position":[0.79,0.61,0],"size":0.32,"color":"#ccd6e0","label":"H"},{"shape":"rod","from":[0,0,0],"to":[-0.79,0.61,0],"radius":0.1},{"shape":"rod","from":[0,0,0],"to":[0.79,0.61,0],"radius":0.1}],"camera":{"yaw":12,"pitch":8}}
```

A turned metal spindle with an accent collar:
```json
{"objects":[{"shape":"lathe","profile":[[-1.2,0],[-1.2,0.33],[-1.15,0.38],[-0.5,0.38],[-0.43,0.65],[0.2,0.65],[0.27,0.35],[1.15,0.35],[1.2,0.3],[1.2,0]],"color":"#97a9bd","material":"metal"},{"shape":"cylinder","position":[0,0.43,0],"scale":[0.82,0.19,0.82],"accent":true}],"height":360}
```

## Simulations

- simulation: {"kind":"pendulum","angle":35,"length":1,"gravity":9.81,"playing":true} or {"kind":"projectile","angle":45,"speed":15,"gravity":1.62,"playing":true}. SI units. Angle 1–85° from vertical for a pendulum released at rest or above horizontal for a throw to the same height. No drag. Gravity in m/s². Interactive play/pause, restart, angle and Earth/Moon controls. Both scene and simulation support optional height (150–620), and playing defaults to false.
