//! Shows a board: moving around on it, and selecting, dragging and resizing blocks.

mod surface;

use crate::{
    board::{Board, BoardEvent},
    camera::Camera,
    input::Input,
    layout::Rect,
};
use agentix_blocks::theme;
use agentix_core::model::Pin;
use gpui::{
    App, Bounds, Context, CursorStyle, Entity, FocusHandle, Focusable, MouseButton,
    MouseDownEvent, MouseMoveEvent, Pixels, Point, ScrollDelta, ScrollEvent, Subscription, Window,
    div, point, prelude::*, px,
};
use std::{cell::Cell, collections::HashMap, rc::Rc, time::Instant};
use surface::Surface;

/// Space between a block and its frame, in canvas pixels.
const FRAME: f32 = 12.;
/// How far the mouse has to move before a click becomes a drag.
const THRESHOLD: f32 = 5.;
/// Half the width of the strip that resizes a block, in window pixels.
const EDGE: f32 = 6.;
/// The handle left of a block, in window pixels. It never lies on the content,
/// because dragging there may select text.
const GRIP: (f32, f32) = (16., 26.);
const GRIP_GAP: f32 = 3.;
const MIN_WIDTH: f32 = 180.;
const ZOOM_STEP: f32 = 1.2;
pub const TITLEBAR: f32 = 40.;

#[derive(Clone, Debug, Default, PartialEq)]
enum Gesture {
    #[default]
    None,
    /// Pressed on empty space: moves the view, or clears the selection if it stays put.
    Pan { moved: bool },
    /// Pressed on a block without having moved yet.
    Press { id: String, add: bool },
    /// Block ids with their distance to the mouse, in canvas pixels.
    Move { blocks: Vec<(String, f32, f32)> },
    Resize { id: String, started: bool },
}

/// The part of a block below the mouse.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Zone {
    #[default]
    Body,
    Grip,
    /// The right edge, which resizes.
    Edge,
}

struct Measured {
    revision: u64,
    width: f32,
    height: f32,
}

pub struct CanvasView {
    board: Entity<Board>,
    input: Entity<Input>,
    focus: FocusHandle,
    camera: Camera,
    /// Window pixels at the bottom that the composer covers.
    covered: Rc<Cell<f32>>,
    /// Scroll along with what the agent writes.
    follow: bool,
    gesture: Gesture,
    start: Point<Pixels>,
    last: Point<Pixels>,
    hovered: Option<String>,
    zone: Zone,
    heights: HashMap<String, Measured>,
    /// Where blocks are shown right now, on the way to their place in the layout.
    shown: HashMap<String, (f32, f32)>,
    /// Painted blocks from back to front.
    rects: Vec<(String, Rect)>,
    bounds: Bounds<Pixels>,
    frame: Option<Instant>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for CanvasView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn view_size(window: &Window) -> (f32, f32) {
    let size = window.viewport_size();
    (size.width.into(), f32::from(size.height) - TITLEBAR)
}

impl CanvasView {
    pub fn new(
        board: Entity<Board>,
        input: Entity<Input>,
        covered: Rc<Cell<f32>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let camera = Camera::new(view_size(window));
        let busy = board.update(cx, |board, cx| {
            board.set_scale(camera.zoom, cx);
            board.busy()
        });
        let subscriptions = vec![
            cx.observe(&board, |_, _, cx| cx.notify()),
            cx.subscribe(&board, |view, _, event, _| match event {
                BoardEvent::Sent => view.follow = true,
            }),
            cx.observe_window_bounds(window, |view, window, cx| {
                view.camera.resize(view_size(window));
                view.zoomed(cx);
            }),
        ];
        Self {
            board,
            input,
            focus: cx.focus_handle(),
            camera,
            covered,
            follow: busy,
            gesture: Gesture::None,
            start: Point::default(),
            last: Point::default(),
            hovered: None,
            zone: Zone::Body,
            heights: HashMap::new(),
            shown: HashMap::new(),
            rects: vec![],
            bounds: Bounds::default(),
            frame: None,
            _subscriptions: subscriptions,
        }
    }

    // Moving around

    fn zoomed(&mut self, cx: &mut Context<Self>) {
        let zoom = self.camera.zoom;
        self.board.update(cx, |board, cx| board.set_scale(zoom, cx));
        cx.notify();
    }

    fn zoom_to(&mut self, at: (f32, f32), zoom: f32, cx: &mut Context<Self>) {
        self.follow = false;
        self.camera.zoom_at(at, zoom);
        self.zoomed(cx);
    }

    /// One step in or out around the middle of the view.
    pub fn zoom_step(&mut self, closer: bool, cx: &mut Context<Self>) {
        let factor = if closer { ZOOM_STEP } else { 1. / ZOOM_STEP };
        let (w, h) = self.camera.size;
        self.zoom_to((w / 2., h / 2.), self.camera.zoom * factor, cx);
    }

    pub fn zoom_reset(&mut self, cx: &mut Context<Self>) {
        self.camera.fit();
        self.zoomed(cx);
    }

    fn scroll(&mut self, e: &ScrollEvent, cx: &mut Context<Self>) {
        let delta = e.delta.pixel_delta(px(32.));
        let (mut dx, mut dy) = (f32::from(delta.x), f32::from(delta.y));
        if e.modifiers.control {
            let at = self.local(e.position);
            self.zoom_to(at, self.camera.zoom * (dy * 0.002).exp(), cx);
            return;
        }
        if e.modifiers.shift && dx == 0. {
            (dx, dy) = (dy, 0.);
        }
        self.follow = false;
        match e.delta {
            // Notches of a wheel would jump, a trackpad is already smooth.
            ScrollDelta::Lines(_) => self.camera.glide(dx, dy),
            ScrollDelta::Pixels(_) => self.camera.pan(dx, dy),
        }
        cx.notify();
    }

    // Mouse

    fn local(&self, position: Point<Pixels>) -> (f32, f32) {
        let p = position - self.bounds.origin;
        (p.x.into(), p.y.into())
    }

    /// Mouse position in canvas pixels.
    fn canvas_point(&self, position: Point<Pixels>) -> (f32, f32) {
        let (x, y) = self.local(position);
        self.camera.to_canvas(x, y)
    }

    fn rect(&self, id: &str) -> Option<Rect> {
        self.rects.iter().find(|(i, _)| i == id).map(|(_, r)| *r)
    }

    fn grip(&self, block: &Rect) -> Rect {
        let zoom = self.camera.zoom;
        Rect {
            x: block.x - (GRIP.0 + GRIP_GAP) / zoom,
            y: block.y,
            w: GRIP.0 / zoom,
            h: GRIP.1 / zoom,
        }
    }

    /// The block at a point, and which part of it.
    fn hit(&self, position: Point<Pixels>, cx: &App) -> Option<(String, Zone)> {
        let (x, y) = self.canvas_point(position);
        let edge = EDGE / self.camera.zoom;
        let selected = &self.board.read(cx).selected;
        let on_grip = |id: &String, rect: &Rect| {
            self.hovered.as_ref() == Some(id) && self.grip(rect).contains(x, y)
        };
        let on_edge = |id: &String, rect: &Rect| {
            let frame = rect.grow(FRAME);
            let visible = selected.contains(id) || self.hovered.as_ref() == Some(id);
            visible && (x - frame.right()).abs() <= edge && y >= frame.y && y < frame.bottom()
        };
        let front = || self.rects.iter().rev();
        let grip = front().find(|(id, rect)| on_grip(id, rect));
        let edge = || front().find(|(id, rect)| on_edge(id, rect));
        let body = || front().find(|(_, rect)| rect.grow(FRAME).contains(x, y));
        grip.map(|(id, _)| (id.clone(), Zone::Grip))
            .or_else(|| edge().map(|(id, _)| (id.clone(), Zone::Edge)))
            .or_else(|| body().map(|(id, _)| (id.clone(), Zone::Body)))
    }

    fn mouse_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // An empty input keeps the focus: one can go on typing right away.
        // Text that was just selected in a block needs it for copying, though.
        if self.input.read(cx).text().is_empty() && !window.default_prevented() {
            window.focus(&self.input.focus_handle(cx), cx);
            window.prevent_default();
        }
        self.start = e.position;
        self.last = e.position;
        let hit = self.hit(e.position, cx);
        self.gesture = match (e.button, hit) {
            (MouseButton::Left, Some((id, Zone::Edge))) => Gesture::Resize { id, started: false },
            (MouseButton::Left, Some((id, _))) => Gesture::Press {
                id,
                add: e.modifiers.control || e.modifiers.shift,
            },
            (MouseButton::Left | MouseButton::Middle, _) => Gesture::Pan { moved: false },
            _ => return,
        };
        cx.notify();
    }

    fn mouse_move(&mut self, e: &MouseMoveEvent, over: bool, cx: &mut Context<Self>) {
        if self.gesture == Gesture::None {
            let hit = if over && e.pressed_button.is_none() {
                self.hit(e.position, cx)
            } else {
                None
            };
            let zone = hit.as_ref().map(|(_, zone)| *zone).unwrap_or_default();
            let hovered = hit.map(|(id, _)| id);
            if hovered != self.hovered || zone != self.zone {
                self.hovered = hovered;
                self.zone = zone;
                cx.notify();
            }
            return;
        }
        if e.pressed_button.is_none() {
            // The button was released outside of the window.
            return self.mouse_up(e.position, cx);
        }
        let from_start = e.position - self.start;
        let moved = self.is_drag(e.position);
        let step = e.position - self.last;
        self.last = e.position;
        match std::mem::take(&mut self.gesture) {
            Gesture::Pan { moved: before } => {
                if before {
                    self.camera.pan(step.x.into(), step.y.into());
                } else if moved {
                    self.follow = false;
                    self.camera.pan(from_start.x.into(), from_start.y.into());
                }
                self.gesture = Gesture::Pan {
                    moved: before || moved,
                };
            }
            Gesture::Press { id, .. } if moved => {
                self.gesture = self.start_move(id, cx);
                self.drag(e.position, cx);
            }
            Gesture::Resize { id, started } if moved || started => {
                if !started {
                    self.follow = false;
                    self.board.update(cx, |board, _| board.begin_edit());
                }
                if let Some(rect) = self.rect(&id) {
                    let (x, _) = self.canvas_point(e.position);
                    let pin = Pin {
                        x: rect.x,
                        y: rect.y,
                        w: Some((x - FRAME - rect.x).max(MIN_WIDTH)),
                    };
                    self.board.update(cx, |board, cx| board.pin(&id, pin, cx));
                }
                self.gesture = Gesture::Resize { id, started: true };
            }
            Gesture::Move { blocks } => {
                self.gesture = Gesture::Move { blocks };
                self.drag(e.position, cx);
            }
            gesture => self.gesture = gesture,
        }
        cx.notify();
    }

    fn is_drag(&self, position: Point<Pixels>) -> bool {
        let way = position - self.start;
        f32::from(way.x).hypot(f32::from(way.y)) >= THRESHOLD
    }

    /// Takes the pressed block along, or the whole selection it belongs to.
    fn start_move(&mut self, id: String, cx: &mut Context<Self>) -> Gesture {
        self.follow = false;
        let (x, y) = self.canvas_point(self.start);
        let ids = self.board.update(cx, |board, _| {
            board.begin_edit();
            if board.selected.contains(&id) {
                board.selected.clone()
            } else {
                vec![id]
            }
        });
        let blocks = ids.into_iter().filter_map(|id| {
            let rect = self.rect(&id)?;
            Some((id, x - rect.x, y - rect.y))
        });
        Gesture::Move {
            blocks: blocks.collect(),
        }
    }

    fn drag(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Gesture::Move { blocks } = &self.gesture else {
            return;
        };
        let (x, y) = self.canvas_point(position);
        self.board.update(cx, |board, cx| {
            for (id, dx, dy) in blocks {
                let w = board.block(id).and_then(|b| b.pin).and_then(|p| p.w);
                let (x, y) = (x - dx, y - dy);
                board.pin(id, Pin { x, y, w }, cx);
            }
        });
    }

    fn mouse_up(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        match std::mem::take(&mut self.gesture) {
            // The block kept the movement to itself, to select text.
            Gesture::Press { .. } if self.is_drag(position) => {}
            Gesture::Press { id, add } => {
                self.board.update(cx, |board, cx| board.select(&id, add, cx));
            }
            Gesture::Pan { moved: false } => self.board.update(cx, Board::deselect),
            Gesture::None => return,
            _ => {}
        }
        cx.notify();
    }

    fn cursor(&self) -> Option<CursorStyle> {
        match self.gesture {
            Gesture::Resize { .. } => Some(CursorStyle::ResizeLeftRight),
            Gesture::Pan { moved: true } | Gesture::Move { .. } => Some(CursorStyle::ClosedHand),
            _ => match self.zone {
                Zone::Body => None,
                Zone::Grip => Some(CursorStyle::OpenHand),
                Zone::Edge => Some(CursorStyle::ResizeLeftRight),
            },
        }
    }

    /// Is this block in the user's hand? Then it follows the mouse without delay.
    fn held(&self, id: &str) -> bool {
        match &self.gesture {
            Gesture::Move { blocks } => blocks.iter().any(|(i, ..)| i == id),
            Gesture::Resize { id: i, .. } => i == id,
            _ => false,
        }
    }

    #[cfg(test)]
    pub fn top_of(&self, id: &str) -> f32 {
        self.rect(id).unwrap().y
    }

    #[cfg(debug_assertions)]
    pub fn hover(&mut self, id: String, cx: &mut Context<Self>) {
        self.hovered = Some(id);
        cx.notify();
    }

    fn origin(&self, rect: &Rect) -> Point<Pixels> {
        let (x, y) = self.camera.to_view(rect.x, rect.y);
        self.bounds.origin + point(px(x), px(y))
    }
}

impl Render for CanvasView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context("Canvas")
            .track_focus(&self.focus)
            .size_full()
            .bg(theme::surface())
            .text_color(theme::text())
            .child(Surface(cx.entity()))
    }
}
