//! The window's edge. macOS rounds, shadows and resizes windows itself. On Linux
//! that is up to the app, unless the desktop insists on its own title bar.

use gpui::{
    BoxShadow, Corners, CursorStyle, Decorations, Div, MouseButton, Pixels, Point, ResizeEdge,
    Stateful, Tiling, Window, black, div, point, prelude::*, px,
};

use crate::theme::Palette;

/// Room around the window for its shadow, which also catches the mouse for resizing.
pub const MARGIN: Pixels = px(16.);
pub const CORNER: Pixels = px(12.);
const CORNER_GRIP: Pixels = px(24.);
/// Where the close, minimize and zoom buttons of macOS go: in line with the search
/// icon below them and the buttons at the other end.
pub const MAC_BUTTONS: Point<Pixels> = point(px(15.), px(16.));

/// Room to leave for those buttons above the search. Full screen has none.
pub fn buttons_height(window: &Window) -> Pixels {
    if cfg!(target_os = "macos") && !window.is_fullscreen() {
        px(34.)
    } else {
        px(0.)
    }
}

pub fn frame(content: Stateful<Div>, palette: Palette, window: &mut Window) -> Div {
    let frame = div().size_full();
    let content = content.bg(palette.sheet);
    let Decorations::Client { tiling } = window.window_decorations() else {
        return frame.child(content);
    };
    window.set_client_inset(MARGIN);
    // An edge that touches the screen's or another window's has no shadow and
    // can't be dragged.
    let corners = corners(tiling);
    frame
        .when(!tiling.top, |frame| {
            frame
                .pt(MARGIN)
                .child(handle(ResizeEdge::Top).top_0().left_0().right_0().h(MARGIN))
        })
        .when(!tiling.bottom, |frame| {
            frame.pb(MARGIN).child(
                handle(ResizeEdge::Bottom)
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(MARGIN),
            )
        })
        .when(!tiling.left, |frame| {
            frame.pl(MARGIN).child(
                handle(ResizeEdge::Left)
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(MARGIN),
            )
        })
        .when(!tiling.right, |frame| {
            frame.pr(MARGIN).child(
                handle(ResizeEdge::Right)
                    .right_0()
                    .top_0()
                    .bottom_0()
                    .w(MARGIN),
            )
        })
        .child(
            content
                .overflow_hidden()
                .rounded_tl(corners.top_left)
                .rounded_tr(corners.top_right)
                .rounded_bl(corners.bottom_left)
                .rounded_br(corners.bottom_right)
                .border_1()
                .border_color(palette.edge)
                .shadow(vec![shadow()]),
        )
        // Last, so that they win over the edges and the bars they reach into.
        .when(corners.top_left > px(0.), |frame| {
            frame.child(
                handle(ResizeEdge::TopLeft)
                    .top_0()
                    .left_0()
                    .size(CORNER_GRIP),
            )
        })
        .when(corners.top_right > px(0.), |frame| {
            frame.child(
                handle(ResizeEdge::TopRight)
                    .top_0()
                    .right_0()
                    .size(CORNER_GRIP),
            )
        })
        .when(corners.bottom_left > px(0.), |frame| {
            frame.child(
                handle(ResizeEdge::BottomLeft)
                    .bottom_0()
                    .left_0()
                    .size(CORNER_GRIP),
            )
        })
        .when(corners.bottom_right > px(0.), |frame| {
            frame.child(
                handle(ResizeEdge::BottomRight)
                    .bottom_0()
                    .right_0()
                    .size(CORNER_GRIP),
            )
        })
}

/// Fits in the margin.
pub fn shadow() -> BoxShadow {
    BoxShadow {
        color: black().opacity(0.35),
        offset: point(px(0.), px(3.)),
        blur_radius: px(12.),
        spread_radius: px(0.),
        inset: false,
    }
}

/// How round the frame's corners are. Something that fills one has to match it,
/// because gpui only clips to rectangles.
pub fn window_corners(window: &Window) -> Corners<Pixels> {
    match window.window_decorations() {
        Decorations::Client { tiling } => corners(tiling),
        Decorations::Server => Corners::default(),
    }
}

fn corners(tiling: Tiling) -> Corners<Pixels> {
    let corner = |tiled: bool| if tiled { px(0.) } else { CORNER };
    Corners {
        top_left: corner(tiling.top || tiling.left),
        top_right: corner(tiling.top || tiling.right),
        bottom_left: corner(tiling.bottom || tiling.left),
        bottom_right: corner(tiling.bottom || tiling.right),
    }
}

fn handle(edge: ResizeEdge) -> Div {
    div()
        .absolute()
        .cursor(match edge {
            ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
            ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
            ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
            ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
        })
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            window.start_window_resize(edge);
        })
}

/// Lets a bar move the window, like a title bar.
pub fn draggable(bar: Stateful<Div>) -> Stateful<Div> {
    bar.on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
}
