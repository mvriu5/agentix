use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Markdown.
    #[default]
    Text,
    /// JSON, see `guide.md`.
    Chart,
    /// JSON, see `guide.md`.
    Stats,
    /// JSON `{"src", "alt"}`: an http(s) URL or a local path.
    Image,
    /// Raw SVG markup.
    Svg,
    Grid,
    Comparison,
    Form,
    Variants,
    Live,
    /// Click-to-load web content, always shown in the preview drawer.
    #[serde(alias = "embed")]
    Iframe,
    Tool,
    Kanban,
    Calendar,
    Timeline,
    Mindmap,
    Flowchart,
    Map,
    Scene,
    Simulation,
    Widget,
}

impl Kind {
    /// The name used in tags and in saved files.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Text => "text",
            Kind::Chart => "chart",
            Kind::Stats => "stats",
            Kind::Image => "image",
            Kind::Svg => "svg",
            Kind::Grid => "grid",
            Kind::Comparison => "comparison",
            Kind::Form => "form",
            Kind::Variants => "variants",
            Kind::Live => "live",
            Kind::Iframe => "iframe",
            Kind::Tool => "tool",
            Kind::Kanban => "kanban",
            Kind::Calendar => "calendar",
            Kind::Timeline => "timeline",
            Kind::Mindmap => "mindmap",
            Kind::Flowchart => "flowchart",
            Kind::Map => "map",
            Kind::Scene => "scene",
            Kind::Simulation => "simulation",
            Kind::Widget => "widget",
        }
    }

    /// Anything unknown is shown as text, so that nothing the agent wrote is lost.
    pub fn parse(name: &str) -> Kind {
        match name.trim().to_ascii_lowercase().as_str() {
            "chart" => Kind::Chart,
            "stats" => Kind::Stats,
            "image" => Kind::Image,
            "svg" => Kind::Svg,
            "grid" | "table" => Kind::Grid,
            "comparison" => Kind::Comparison,
            "form" | "controls" => Kind::Form,
            "variants" => Kind::Variants,
            "live" => Kind::Live,
            "tool" => Kind::Tool,
            "iframe" | "embed" => Kind::Iframe,
            "kanban" => Kind::Kanban,
            "calendar" => Kind::Calendar,
            "timeline" => Kind::Timeline,
            "mindmap" => Kind::Mindmap,
            "flowchart" => Kind::Flowchart,
            "map" => Kind::Map,
            "scene" | "3d" => Kind::Scene,
            "simulation" => Kind::Simulation,
            "widget" | "preview" | "code" => Kind::Widget,
            _ => Kind::Text,
        }
    }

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
