use serde::{Deserialize, Serialize};

// A single spelling for saved documents and the agent protocol.
macro_rules! block_kinds {
    ($($(#[$attr:meta])* $kind:ident => $name:literal,)+) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        pub enum Kind {
            $($(#[$attr])* #[serde(rename = $name)] $kind,)+
        }
        impl Kind {
            pub fn as_str(self) -> &'static str {
                match self { $(Self::$kind => $name,)+ }
            }
            pub fn parse(name: &str) -> Self {
                match name.trim().to_ascii_lowercase().as_str() {
                    $($name => Self::$kind,)+
                    "table" => Self::Grid,
                    "controls" => Self::Form,
                    "embed" => Self::Iframe,
                    "3d" => Self::Scene,
                    "preview" | "code" => Self::Widget,
                    _ => Self::Text,
                }
            }
        }
        #[test]
        fn canonical_names_round_trip() {
            $(assert_eq!(Kind::parse(Kind::$kind.as_str()), Kind::$kind);
              assert_eq!(serde_json::to_value(Kind::$kind).unwrap(), $name);)+
        }
    };
}

block_kinds! {
    /// Markdown.
    #[default]
    Text => "text",
    /// JSON, see `guide.md`.
    Chart => "chart",
    /// JSON, see `guide.md`.
    Stats => "stats",
    /// JSON `{"src", "alt"}`: an http(s) URL or a local path.
    Image => "image",
    /// Raw SVG markup.
    Svg => "svg",
    Grid => "grid",
    Comparison => "comparison",
    Form => "form",
    Variants => "variants",
    Live => "live",
    /// Click-to-load web content, always shown in the preview drawer.
    #[serde(alias = "embed")]
    Iframe => "iframe",
    Tool => "tool",
    Kanban => "kanban",
    Calendar => "calendar",
    Timeline => "timeline",
    Mindmap => "mindmap",
    Flowchart => "flowchart",
    Map => "map",
    Scene => "scene",
    Simulation => "simulation",
    Widget => "widget",
}

impl Kind {
    pub fn is_json(self) -> bool {
        !matches!(self, Kind::Text | Kind::Svg)
    }
}

/// Width in the automatic layout, as a share of the 1200 px content column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Width {
    Third,
    Half,
    #[serde(rename = "two-thirds")]
    TwoThirds,
    #[default]
    Full,
}

impl Width {
    pub fn as_str(self) -> &'static str {
        match self {
            Width::Third => "third",
            Width::Half => "half",
            Width::TwoThirds => "two-thirds",
            Width::Full => "full",
        }
    }

    pub fn parse(name: &str) -> Option<Width> {
        Some(match name.trim().to_ascii_lowercase().as_str() {
            "third" | "1/3" => Width::Third,
            "half" | "1/2" => Width::Half,
            "two-thirds" | "2/3" => Width::TwoThirds,
            "full" => Width::Full,
            _ => return None,
        })
    }
}

/// Where the user dragged a block to, in canvas pixels.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    pub x: f32,
    pub y: f32,
    /// Set once the user resized the block.
    pub w: Option<f32>,
}

/// Visible canvas area when this block was added. Unlike a pin this is a
/// placement preference, so growing blocks can still make room for each other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Space {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// Pinned columns with rows that follow the measured height of preceding rows.
/// Separate from user groups so a dashboard can contain several groups.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DashboardRow {
    pub id: u64,
    pub row: usize,
    pub gap: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Block {
    pub id: String,
    pub kind: Kind,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub width: Width,
    pub body: String,
    #[serde(default)]
    pub pin: Option<Pin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<Space>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub comments: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<Vec<(f32, f32)>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dashboard: Option<DashboardRow>,
    /// The agent is still writing `body`, so JSON and SVG may be incomplete.
    #[serde(skip)]
    pub streaming: bool,
    /// What the agent has written so far. New blocks and text show it in `body`
    /// right away. A chart, image or drawing that is being replaced keeps its
    /// old `body` until the new one is complete.
    #[serde(skip)]
    pub draft: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Canvas {
    #[serde(default)]
    pub title: Option<String>,
    /// Reading order, which is also the layout order of blocks without a pin.
    pub blocks: Vec<Block>,
}

#[test]
fn protocol_aliases() {
    for (name, kind) in [
        (" TABLE ", Kind::Grid),
        ("controls", Kind::Form),
        ("embed", Kind::Iframe),
        ("3d", Kind::Scene),
        ("preview", Kind::Widget),
        ("code", Kind::Widget),
        ("unknown", Kind::Text),
    ] {
        assert_eq!(Kind::parse(name), kind);
    }
}
