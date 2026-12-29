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
        }
    }

    /// Anything unknown is shown as text, so that nothing the agent wrote is lost.
    pub fn parse(name: &str) -> Kind {
        match name.trim().to_ascii_lowercase().as_str() {
            "chart" => Kind::Chart,
            "stats" => Kind::Stats,
            "image" => Kind::Image,
            "svg" => Kind::Svg,
            _ => Kind::Text,
        }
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
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Space {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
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
