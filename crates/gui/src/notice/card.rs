//! A small card near the bottom of the screen. A bar along its lower edge shrinks into
//! the middle, and then the card goes.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt, App, Bounds, BoxShadow, Context, FontWeight, Pixels, Render, Role,
    SharedString, Task, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind,
    WindowOptions, div, font, point, prelude::*, px, size,
};

use super::Notice;
use crate::{
    frame,
    theme::{self, Palette},
};

const SHOWN: Duration = Duration::from_secs(1);
const HEIGHT: Pixels = px(40.);
/// A name that needs more is cut off.
const WIDEST: Pixels = px(360.);
/// How far above the bottom it is.
const RISE: Pixels = px(72.);
const PADDING: Pixels = px(16.);
const GAP: Pixels = px(9.);
const LIGHT: Pixels = px(9.);
const EDGE: Pixels = px(1.);
const BAR: Pixels = px(2.5);

/// macOS rounds, shadows and fades the card itself.
const MAC: bool = cfg!(target_os = "macos");
const MARGIN: Pixels = if MAC { px(0.) } else { frame::MARGIN };
const CORNER: Pixels = if MAC { px(0.) } else { frame::CORNER };
const FADE: Duration = Duration::from_millis(if MAC { 0 } else { 120 });

pub struct Card {
    pub notice: Notice,
    font: SharedString,
    width: Pixels,
    _close: Task<()>,
}

/// Fails where the desktop lets no app place a window.
pub fn open(
    notice: Notice,
    window: &Window,
    cx: &mut App,
) -> Task<gpui::Result<WindowHandle<Card>>> {
    let family = theme::font(cx);
    let mut bold = font(family.clone());
    bold.weight = FontWeight::MEDIUM;
    let what = theme::text_width(&notice.what, bold, px(14.), window);
    let name = theme::text_width(&notice.name, font(family.clone()), px(14.), window);
    let width = ((EDGE + PADDING) * 2. + LIGHT + GAP + what + GAP + name).min(WIDEST);

    let display = window.display(cx);
    // An X11 screen spans all monitors, so there only the window tells which one it is on.
    let area = display
        .as_ref()
        .filter(|_| MAC)
        .map_or(window.bounds(), |display| display.visible_bounds());
    let size = size(width + MARGIN * 2., HEIGHT + MARGIN * 2.);
    let left = area.center().x - size.width / 2.;
    let top = area.bottom() - RISE - HEIGHT - MARGIN;
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(left, top), size))),
        display_id: display.map(|display| display.id()),
        titlebar: None,
        focus: false,
        kind: kind(cx),
        // You are in another app by now, and the bar should still move smoothly.
        inactive_frame_interval: None,
        window_background: if MAC {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Transparent
        },
        app_id: Some("cuecard".into()),
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        #[cfg(target_os = "macos")]
        crate::macos::keep_panels();
        // On Wayland, clicks go to what is behind the card.
        window.set_input_region(Some(&[]));
        cx.new(|cx| Card {
            notice,
            font: family,
            width,
            _close: cx.spawn_in(window, async move |_, cx| {
                cx.background_executor().timer(SHOWN + FADE).await;
                // Fails only when it is gone already.
                let _ = cx.update(|window, _| window.remove_window());
            }),
        })
    })
}

#[cfg(target_os = "linux")]
fn kind(cx: &App) -> WindowKind {
    use gpui::layer_shell::{Anchor, KeyboardInteractivity, LayerShellOptions};

    if cx.compositor_name() != "Wayland" {
        return WindowKind::PopUp;
    }
    WindowKind::LayerShell(LayerShellOptions {
        namespace: "cuecard".into(),
        anchor: Anchor::BOTTOM,
        margin: Some((px(0.), px(0.), RISE - MARGIN, px(0.))),
        keyboard_interactivity: KeyboardInteractivity::None,
        ..Default::default()
    })
}

#[cfg(not(target_os = "linux"))]
fn kind(_: &App) -> WindowKind {
    WindowKind::PopUp
}

impl Render for Card {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::new(window.appearance());
        let Notice { what, name } = self.notice.clone();
        let width = self.width;
        let light = div()
            .size(LIGHT)
            .flex_none()
            .rounded_full()
            .bg(palette.green)
            .shadow(vec![BoxShadow {
                color: palette.green.opacity(0.6),
                offset: point(px(0.), px(0.)),
                blur_radius: px(4.),
                spread_radius: px(1.),
                inset: false,
            }]);
        let card = div()
            .id("notice")
            .role(Role::Status)
            .aria_label(format!("{what} {name}"))
            .size_full()
            .flex()
            .items_center()
            .gap(GAP)
            .px(PADDING)
            .bg(palette.sheet)
            .when(!MAC, |card| {
                card.rounded(CORNER)
                    .border(EDGE)
                    .border_color(palette.edge)
                    .shadow(vec![frame::shadow()])
            })
            .font_family(self.font.clone())
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(palette.text)
            .child(light)
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::MEDIUM)
                    .child(what),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(palette.secondary)
                    .child(name),
            );
        let still = cx.reduce_motion();
        div().p(MARGIN).child(
            div()
                .relative()
                .w(width)
                .h(HEIGHT)
                .child(card)
                .with_animation(
                    "time left",
                    Animation::new(SHOWN + FADE),
                    move |card, at| {
                        let (left, opacity) = look(at, still);
                        card.opacity(opacity).child(bar(width, left, palette))
                    },
                ),
        )
    }
}

/// How much is left of the bar and how solid the card is, `at` this part of its time.
fn look(at: f32, still: bool) -> (f32, f32) {
    // Without motion gpui only draws the end, when the card is gone.
    if still {
        return (1., 1.);
    }
    let passed = (SHOWN + FADE).mul_f32(at);
    let left = 1. - passed.div_duration_f32(SHOWN);
    let opacity = match passed.checked_sub(SHOWN) {
        Some(fading) if !MAC => 1. - fading.div_duration_f32(FADE),
        _ => 1.,
    };
    (left.max(0.), opacity.max(0.))
}

/// The card's lower edge, of which you see `left` in the middle. It is the border of
/// something as large as the card, because that way it follows the round corners.
fn bar(width: Pixels, left: f32, palette: Palette) -> impl IntoElement {
    let hidden = width * ((1. - left) / 2.);
    div()
        .absolute()
        .top_0()
        .left(hidden)
        .w(width * left)
        .h(HEIGHT)
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top_0()
                .left(-hidden)
                .w(width)
                .h(HEIGHT)
                .rounded(CORNER)
                .border_b(BAR)
                .border_color(palette.green),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_shrinks_before_the_card_fades() {
        let after = |seconds: f32| look(seconds / (SHOWN + FADE).as_secs_f32(), false);

        assert_eq!(after(0.), (1., 1.));
        let (left, opacity) = after(0.5);
        assert!((left - 0.5).abs() < 0.01);
        assert_eq!(opacity, 1.);
        assert!(after(1.).0 < 0.01);
    }

    #[test]
    fn stays_visible_without_motion() {
        assert_eq!(look(1., true), (1., 1.));
    }
}
