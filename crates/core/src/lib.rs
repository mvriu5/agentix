//! Everything that does not need a window: the canvas model, the protocol the
//! agents write in, and the processes that run them.

pub mod agent;
pub mod bindings;
pub mod expr;
pub mod model;
pub mod protocol;
pub mod spatial;

/// System prompt for every agent. Also the reference for block formats.
pub const GUIDE: &str = concat!(
    include_str!("guide.md"),
    include_str!("../../../docs/tools.md"),
    "\n# Native components and live data\n",
    include_str!("../../../docs/form.md"),
    "\n",
    include_str!("../../../docs/grid.md"),
    "\n",
    include_str!("../../../docs/bindings.md"),
    "\n",
    include_str!("../../../docs/planning.md"),
    "\n",
    include_str!("../../../docs/diagrams.md"),
    "\n",
    include_str!("../../../docs/map.md"),
    "\n",
    include_str!("../../../docs/science.md"),
    "\n",
    include_str!("../../../docs/widget.md"),
    "\n",
    include_str!("../../../docs/spatial.md"),
    "\nThe reference examples above illustrate schemas. Respond only with standalone canvas tags. Never wrap them in code fences.",
);
