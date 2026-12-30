//! How the section and the text below it look.

use std::iter;

use gpui::{
    App, Bounds, Context, Div, ElementId, Focusable, FontWeight, Hsla, IntoElement, Pixels, Role,
    ScrollHandle, SharedString, Stateful, TextRun, Transformation, Window, canvas, div, fill, font,
    percentage, prelude::*, px, size, svg, transparent_black,
};
use gpui_base::input::{self, InlineTokenClickEvent, Input, Textarea};

use super::{Entry, Launcher, Row};
use crate::{
    cli::{Choice, Picks},
    launcher::{
        accessibility,
        view::{icon_button, pressable, style_field, tooltip},
    },
    theme::{CHEVRON, CROSS, INSERT, PIN, Palette},
};

/// The widest that the names on the left can get.
const NAMES: Pixels = px(110.);

/// What the pin of the default says.
const DEFAULT: &str = "Picked when you open this prompt";

impl Launcher {
    pub(in crate::launcher) fn render_section(
        &self,
        palette: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let empty = self.section.choices.is_empty();
        if empty && self.section.rows.is_none() {
            return None;
        }
        let used = self.used(cx);
        let picks = self.picks_here();
        let folded = Self::folded(cx);
        let section = div()
            .key_context(match self.section.rows {
                Some(_) => "Choices",
                None => "Choices Picking",
            })
            .flex_none()
            .mx(px(26.))
            .mb(px(8.))
            .border_t_1()
            .border_b_1()
            .border_color(palette.line)
            .child(self.render_head(&used, &picks, palette, cx));
        if folded || empty {
            return Some(section);
        }
        // Leaves room for the text and the buttons in a small window.
        let height = window.viewport_size().height - px(300.);
        let rows = div()
            .id("choice-rows")
            .flex()
            .flex_col()
            .gap(px(6.))
            .pt(px(5.))
            .pb(px(8.))
            .max_h(height.clamp(px(60.), px(200.)))
            .overflow_y_scroll()
            .track_scroll(&self.section.scroll);
        let shown: Vec<_> = iter::zip(0.., &self.section.choices)
            .filter(|(at, _)| self.section.rows.is_some() || used[*at])
            .collect();
        let widths = shown.iter().map(|(_, it)| self.width(&it.name, window));
        let names = widths.fold(px(0.), Pixels::max).min(NAMES);
        let rows = rows.children(
            shown
                .into_iter()
                .map(|(at, choice)| match &self.section.rows {
                    Some(rows) => self.render_row(at, &rows[at], used[at], palette, window, cx),
                    None => self.render_choice(choice, &picks, names, palette, window, cx),
                }),
        );
        let typing = self.entry_with_keyboard(window, cx).is_some();
        Some(section.child(rows.when(typing, |rows| rows.child(reveal(&self.section.scroll)))))
    }

    /// The line you fold the section with. Folded, it says what is picked.
    fn render_head(
        &self,
        used: &[bool],
        picks: &Picks,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let folded = Self::folded(cx);
        let used = self.section.choices.iter().zip(used);
        let picked = used.filter(|(_, used)| **used).map(|(choice, _)| {
            let picked = choice.picked(picks).map(str::to_owned);
            picked.unwrap_or_else(|| format!("{}?", choice.name))
        });
        let picked = picked.collect::<Vec<_>>().join("  ·  ");
        let title = match folded && !picked.is_empty() {
            true => picked,
            false => "Choices".to_owned(),
        };
        let turn = Transformation::rotate(percentage(if folded { 0. } else { 0.25 }));
        div()
            .h(px(32.))
            .flex()
            .items_center()
            .gap(px(2.))
            .when(self.section.choices.is_empty(), |head| {
                head.child(
                    div()
                        .flex_1()
                        .text_color(palette.secondary)
                        .child("Choices"),
                )
            })
            .when(!self.section.choices.is_empty(), |head| {
                head.child(
                    pressable("fold", "Choices")
                        .aria_label(title.clone())
                        .aria_expanded(!folded)
                        .flex_1()
                        .min_w_0()
                        .h(px(24.))
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .text_color(palette.secondary)
                        .hover(|button| button.text_color(palette.text))
                        .child(
                            svg()
                                .path(CHEVRON)
                                .size(px(12.))
                                .flex_none()
                                .text_color(palette.secondary)
                                .with_transformation(turn),
                        )
                        .child(div().min_w_0().truncate().child(title))
                        .on_click(cx.listener(|this, _, window, cx| match Self::folded(cx) {
                            true => this.unfold(cx),
                            false => this.fold(window, cx),
                        })),
                )
            })
            .when(self.section.rows.is_some(), |head| {
                head.child(
                    pressable("new-value", "New value")
                        .h(px(24.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .px(px(8.))
                        .rounded(px(6.))
                        .text_size(px(12.))
                        .text_color(palette.secondary)
                        .hover(|button| button.bg(palette.hover).text_color(palette.text))
                        .child("New value")
                        .tooltip(tooltip(
                            "Select words in the text first to use them as its first choice",
                            palette,
                        ))
                        .on_click(cx.listener(|this, _, window, cx| this.new_value(window, cx))),
                )
            })
    }

    /// How wide these words are in the section.
    fn width(&self, words: &str, window: &Window) -> Pixels {
        let run = TextRun {
            len: words.len(),
            font: font(self.font.clone()),
            color: Default::default(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let text = window.text_system();
        let line = text.shape_line(words.to_owned().into(), px(13.), &[run], None);
        line.width.ceil()
    }

    /// A choice with what there is to pick from.
    fn render_choice(
        &self,
        choice: &Choice,
        picks: &Picks,
        names: Pixels,
        palette: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let name = SharedString::from(choice.name.clone());
        let picked = choice.picked(picks);
        let other = self.section.others.get(&choice.name);
        div()
            .flex()
            .items_start()
            .gap(px(12.))
            .rounded(px(6.))
            .when(self.is_selected_in_text(&choice.name, window, cx), |row| {
                row.bg(palette.hover)
            })
            .child(
                div()
                    .w(names)
                    .flex_none()
                    .truncate()
                    .line_height(px(24.))
                    .text_color(palette.secondary)
                    .child(name.clone()),
            )
            .child(
                div()
                    .id(ElementId::Name(format!("options-{name}").into()))
                    .role(Role::Group)
                    .aria_label(name.clone())
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .gap_x(px(7.))
                    .gap_y(px(4.))
                    .children(choice.options.iter().map(|option| {
                        let on = picked == Some(option);
                        self.render_option(choice, option, on, palette, window, cx)
                    }))
                    .child(match other {
                        Some(other) => {
                            let used = !other.words.is_empty();
                            field(other, name.clone(), px(150.), px(8.), palette, cx)
                                .when(used, |field| field.bg(palette.highlight))
                                .into_any_element()
                        }
                        None => {
                            let choice = choice.clone();
                            let id = ElementId::Name(format!("other-{name}").into());
                            option_button(id, "Other…".into(), false, palette)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.write_other(&choice, window, cx);
                                }))
                                .into_any_element()
                        }
                    }),
            )
    }

    /// One option, with a pin at its top left if it is the default.
    fn render_option(
        &self,
        choice: &Choice,
        option: &str,
        on: bool,
        palette: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let default = choice.default.as_deref() == Some(option);
        let id = |what: &str| ElementId::Name(format!("{what}-{}-{option}", choice.name).into());
        let words = SharedString::from(option.to_owned());
        let (name, picked) = (choice.name.clone(), option.to_owned());
        let pick = option_button(id("option"), words.clone(), on, palette)
            .aria_toggled(on.into())
            // Words that may not fit.
            .when(self.width(option, window) > px(190.), |pick| {
                pick.tooltip(tooltip(words, palette))
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.pick_option(&name, &picked, window, cx);
            }));
        div().relative().max_w_full().child(pick).when(
            default && choice.options.len() > 1,
            |pill| {
                let pin = div().id(id("pin")).tooltip(tooltip(DEFAULT, palette));
                pill.child(pinned(pin, palette.amber))
            },
        )
    }

    /// The pin at the top left of a field, which makes its option the default.
    fn render_pin(
        &self,
        at: usize,
        option: usize,
        group: SharedString,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let choice = &self.section.choices[at];
        let words = &self.section.rows.as_ref()?[at].options[option].words;
        if words.is_empty() || choice.options.len() < 2 {
            return None;
        }
        let default = choice.default.as_ref() == Some(words);
        let (hint, color) = match default {
            true => (DEFAULT, palette.amber),
            false => ("Pick this when you open this prompt", palette.faint),
        };
        let id = ElementId::Name(format!("pin-{at}-{option}").into());
        let button = pinned(pressable(id, format!("Start with {words}")), color)
            .aria_toggled(default.into())
            .when(!default, |pin| {
                pin.opacity(0.).group_hover(group, |pin| pin.opacity(1.))
            })
            .tooltip(tooltip(hint, palette));
        Some(button.on_click(cx.listener(move |this, _, _, cx| this.pin(at, option, cx))))
    }

    /// A choice with fields to change its name and options in.
    fn render_row(
        &self,
        at: usize,
        row: &Row,
        used: bool,
        palette: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let name = &self.section.choices[at].name;
        let accepted = row.name.input.read(cx).value().trim() == name;
        let place = match self.section.caret_placed {
            true => "Insert at cursor",
            false => "Insert at end",
        };
        let insert = if used {
            icon_button(("insert", at), place, INSERT, palette).size(px(24.))
        } else {
            option_button(("insert", at), place.into(), false, palette)
                .border_1()
                .border_color(palette.amber)
                .text_color(palette.text)
        };
        let insert = insert.on_click(cx.listener(move |this, _, window, cx| {
            this.insert(at, window, cx);
        }));
        let (missing, again) = if used {
            (None, Some(insert))
        } else {
            (Some(insert), None)
        };
        div()
            .flex()
            .items_start()
            .gap(px(8.))
            .rounded(px(6.))
            .when(self.is_selected_in_text(name, window, cx), |row| {
                row.bg(palette.hover)
            })
            .child(
                field(
                    &row.name,
                    format!("Name of {name}"),
                    NAMES,
                    px(8.),
                    palette,
                    cx,
                )
                .max_w(NAMES)
                .flex_none()
                .bg(transparent_black())
                .border_1()
                .border_color(if accepted { palette.line } else { palette.red })
                .text_color(palette.secondary),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .gap(px(4.))
                    .children(row.options.iter().enumerate().map(|(option, entry)| {
                        let id = ElementId::Name(format!("remove-{at}-{option}").into());
                        let group = SharedString::from(format!("option-{at}-{option}"));
                        let label = format!("Remove {}", entry.words);
                        let remove = icon_button(id, label, CROSS, palette)
                            .w(px(20.))
                            .h(px(24.))
                            .absolute()
                            .right_0()
                            .top_0();
                        field(
                            entry,
                            format!("Choice {} of {name}", option + 1),
                            px(54.),
                            px(20.),
                            palette,
                            cx,
                        )
                        .group(group.clone())
                        .child(remove.on_click(cx.listener(move |this, _, window, cx| {
                            this.remove_option(at, option, window, cx);
                        })))
                        .children(self.render_pin(at, option, group, palette, cx))
                    }))
                    .child(
                        option_button(("add", at), "+ Add".into(), false, palette).on_click(
                            cx.listener(move |this, _, window, cx| this.add_option(at, window, cx)),
                        ),
                    )
                    .when(!used, |row| {
                        row.child(
                            div()
                                .flex_none()
                                .px(px(4.))
                                .line_height(px(24.))
                                .text_size(px(12.))
                                .text_color(palette.secondary)
                                .child("Not in the text"),
                        )
                    })
                    .children(missing),
            )
            .children(again)
            .child(
                icon_button(
                    ("remove", at),
                    format!("Remove {name}, but leave its words in the text"),
                    CROSS,
                    palette,
                )
                .w(px(20.))
                .h(px(24.))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.remove_value(at, window, cx);
                })),
            )
    }

    /// Whether a place in the text that names the choice is what you have selected.
    fn is_selected_in_text(&self, name: &str, window: &Window, cx: &Context<Self>) -> bool {
        let text = self.text.read(cx);
        let selected = text.selected_range();
        text.focus_handle(cx).is_focused(window)
            && text
                .tokens()
                .iter()
                .any(|it| *it.token().id() == name && it.range() == selected)
    }

    /// The text, with the picked words in it.
    pub(in crate::launcher) fn render_text(
        &self,
        palette: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let picks = self.picks_here();
        let choices = self.section.choices.iter();
        let open = choices.filter(|choice| choice.picked(&picks).is_none());
        let open: Vec<_> = open.map(|choice| choice.name.clone()).collect();
        let focused = self.text.focus_handle(cx).is_focused(window);
        // While you type in the section, a faint caret shows where Insert would go.
        let caret = self.section.rows.is_some()
            && self.section.caret_placed
            && self.entry_with_keyboard(window, cx).is_some();
        let text = self.text.clone();
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .pl(px(26.))
            .pr(px(14.))
            .text_size(px(14.))
            .line_height(px(22.))
            .capture_action(cx.listener(|this, _: &input::Copy, _, cx| this.copy_selection(cx)))
            .child(
                Textarea::new(&self.text)
                    .token(move |token, _, _| {
                        let open = open.iter().any(|name| *token.token().id() == *name);
                        let selected = focused && token.is_selected();
                        div()
                            .max_w_full()
                            .h(px(20.))
                            .line_height(px(20.))
                            .px(px(3.))
                            .rounded(px(4.))
                            .truncate()
                            .bg(palette.highlight)
                            .when(selected, |words| words.bg(palette.amber.opacity(0.5)))
                            .when(open, |words| words.text_color(palette.secondary).italic())
                            .child(token.token().label().clone())
                    })
                    .on_token_click(cx.listener(|this, event: &InlineTokenClickEvent, _, cx| {
                        this.show_in_section(event.token().id(), cx);
                    })),
            )
            .when(caret, |page| {
                page.child(
                    canvas(
                        |_, _, _| (),
                        move |_, _, window, cx| {
                            let text = text.read(cx);
                            let at = text.selected_range().end;
                            if let Some(place) = text.range_to_bounds(&(at..at)) {
                                let caret = size(px(2.), place.size.height);
                                window.paint_quad(fill(
                                    Bounds::new(place.origin, caret),
                                    palette.amber.opacity(0.55),
                                ));
                            }
                        },
                    )
                    .absolute()
                    .size_0(),
                )
            })
    }
}

/// Scrolls to the field that just got the keyboard, which asks for it while it is laid out.
/// Goes after the fields.
fn reveal(scroll: &ScrollHandle) -> impl IntoElement {
    let scroll = scroll.clone();
    let prepaint = move |_, window: &mut Window, cx: &mut App| {
        let Some(field) = window.take_autoscroll() else {
            return;
        };
        let (view, mut offset) = (scroll.bounds(), scroll.offset());
        if field.top() < view.top() {
            offset.y += view.top() - field.top();
        } else if field.bottom() > view.bottom() {
            offset.y -= field.bottom() - view.bottom();
        }
        scroll.set_offset(offset);
        window.defer(cx, |window, _| window.refresh());
    };
    canvas(prepaint, |_, _, _, _| ()).absolute().size_0()
}

/// Puts a pin at the top left of what this is in.
fn pinned(place: Stateful<Div>, color: Hsla) -> Stateful<Div> {
    place
        .absolute()
        .top(px(-5.))
        .left(px(-6.))
        .size(px(15.))
        .flex()
        .items_center()
        .justify_center()
        .child(svg().path(PIN).size(px(11.)).flex_none().text_color(color))
}

fn option_button(
    id: impl Into<ElementId>,
    words: SharedString,
    on: bool,
    palette: Palette,
) -> Stateful<Div> {
    pressable(id, words.clone())
        .h(px(24.))
        .max_w_full()
        .flex()
        .items_center()
        .px(px(8.))
        .rounded(px(6.))
        .when(on, |option| {
            option.bg(palette.highlight).font_weight(FontWeight::MEDIUM)
        })
        .when(!on, |option| {
            option
                .text_color(palette.secondary)
                .hover(|option| option.bg(palette.hover))
        })
        .child(div().min_w_0().truncate().child(words))
}

/// A field as wide as what is in it, with this much space after that.
fn field(
    entry: &Entry,
    label: impl Into<SharedString>,
    least: Pixels,
    after: Pixels,
    palette: Palette,
    cx: &mut App,
) -> Div {
    let label = label.into();
    style_field(&entry.input, palette.amber, palette, cx);
    entry.input.update(cx, |input, _| {
        input.set_accessibility(accessibility(Role::TextInput, label.clone()));
    });
    div()
        .debug_selector(|| label.to_string())
        .relative()
        .h(px(24.))
        .min_w(least)
        .max_w_full()
        .pl(px(8.))
        .pr(after)
        .rounded(px(6.))
        .bg(palette.hover)
        .line_height(px(24.))
        .child(
            div()
                .invisible()
                // Room for the caret, or the field would scroll sideways as you type.
                .pr(px(4.))
                .whitespace_nowrap()
                .child(entry.input.read(cx).value()),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .pl(px(8.))
                .pr(after)
                .child(Input::new(&entry.input)),
        )
}
