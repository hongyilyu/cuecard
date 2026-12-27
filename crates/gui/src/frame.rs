//! The window's edge. macOS rounds, shadows and resizes windows itself. On Linux
//! that is up to the app, unless the desktop insists on its own title bar.

use gpui::{
    BoxShadow, CursorStyle, Decorations, Div, MouseButton, Pixels, ResizeEdge, Stateful, Window,
    black, div, point, prelude::*, px,
};

use crate::theme::Palette;

/// Room around the window for its shadow, which also catches the mouse for resizing.
const MARGIN: Pixels = px(16.);
const CORNER: Pixels = px(12.);
const CORNER_GRIP: Pixels = px(24.);
const EDGES: [ResizeEdge; 8] = [
    ResizeEdge::Top,
    ResizeEdge::Bottom,
    ResizeEdge::Left,
    ResizeEdge::Right,
    ResizeEdge::TopLeft,
    ResizeEdge::TopRight,
    ResizeEdge::BottomLeft,
    ResizeEdge::BottomRight,
];

pub fn frame(content: Stateful<Div>, palette: Palette, window: &mut Window) -> Div {
    let frame = div().size_full();
    let content = content.bg(palette.sheet);
    match window.window_decorations() {
        Decorations::Client { tiling } if cfg!(target_os = "linux") => {
            window.set_client_inset(MARGIN);
            if tiling.is_tiled() {
                return frame.child(content);
            }
            frame.p(MARGIN).children(EDGES.map(resize_handle)).child(
                content
                    .overflow_hidden()
                    .rounded(CORNER)
                    .border_1()
                    .border_color(palette.edge)
                    .shadow(vec![BoxShadow {
                        color: black().opacity(0.35),
                        offset: point(px(0.), px(3.)),
                        blur_radius: px(12.),
                        spread_radius: px(0.),
                        inset: false,
                    }]),
            )
        }
        _ => frame.child(content),
    }
}

/// How round something in a corner of the window has to be to stay inside the frame.
pub fn inner_corner(window: &Window) -> Pixels {
    match window.window_decorations() {
        Decorations::Client { tiling } if cfg!(target_os = "linux") && !tiling.is_tiled() => {
            CORNER - px(1.)
        }
        _ => px(0.),
    }
}

fn resize_handle(edge: ResizeEdge) -> impl IntoElement {
    let handle = div().absolute();
    let (handle, cursor) = match edge {
        ResizeEdge::Top => (
            handle.top_0().left_0().right_0().h(MARGIN),
            CursorStyle::ResizeUpDown,
        ),
        ResizeEdge::Bottom => (
            handle.bottom_0().left_0().right_0().h(MARGIN),
            CursorStyle::ResizeUpDown,
        ),
        ResizeEdge::Left => (
            handle.left_0().top_0().bottom_0().w(MARGIN),
            CursorStyle::ResizeLeftRight,
        ),
        ResizeEdge::Right => (
            handle.right_0().top_0().bottom_0().w(MARGIN),
            CursorStyle::ResizeLeftRight,
        ),
        ResizeEdge::TopLeft => (
            handle.top_0().left_0().size(CORNER_GRIP),
            CursorStyle::ResizeUpLeftDownRight,
        ),
        ResizeEdge::TopRight => (
            handle.top_0().right_0().size(CORNER_GRIP),
            CursorStyle::ResizeUpRightDownLeft,
        ),
        ResizeEdge::BottomLeft => (
            handle.bottom_0().left_0().size(CORNER_GRIP),
            CursorStyle::ResizeUpRightDownLeft,
        ),
        ResizeEdge::BottomRight => (
            handle.bottom_0().right_0().size(CORNER_GRIP),
            CursorStyle::ResizeUpLeftDownRight,
        ),
    };
    handle
        .cursor(cursor)
        // The topmost handle takes the press, so a corner wins over the edges it overlaps.
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            window.start_window_resize(edge);
        })
}

/// Lets a bar move the window, like a title bar.
pub fn draggable(bar: Stateful<Div>) -> Stateful<Div> {
    bar.on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
}
