//! How the window looks.

use gpui::{
    AnyElement, AnyView, App, ClickEvent, Context, ElementId, Entity, Focusable, FontWeight, Hsla,
    IntoElement, MouseButton, Render, Role, SharedString, Stateful, Toggled, Window, div,
    prelude::*, px, svg, uniform_list,
};
use gpui_base::input::{Input, InputBaseState, InputEditorStyle, InputModeKind};

use super::{Cancel, Card, ConfirmDelete, Copy, Delete, Edit, Launcher, NewPrompt, choices::fill};
use crate::{
    cli::Picks,
    frame,
    theme::{PENCIL, PLUS, Palette, SEARCH, TAG, TRASH},
};

/// Enough of a prompt to fill its line in the list.
const SNIPPET_LENGTH: usize = 120;

impl Render for Launcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::new(window.appearance());
        style_field(&self.search, palette.amber, palette, cx);
        // Where you can't type, the caret only shows where you are.
        let caret = if self.editing {
            palette.amber
        } else {
            palette.faint
        };
        style_field(&self.title, caret, palette, cx);
        style_field(&self.text, caret, palette, cx);
        style_field(&self.tags, caret, palette, cx);

        let content = div()
            .id("launcher")
            .key_context(if self.confirming_delete {
                "Launcher Confirming"
            } else {
                "Launcher"
            })
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::copy_number))
            .on_action(cx.listener(Self::save))
            .on_action(cx.listener(Self::new_prompt))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::confirm_delete))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::previous_tag))
            .on_action(cx.listener(Self::next_tag))
            .on_action(cx.listener(Self::edit))
            .on_action(cx.listener(Self::edit_search))
            .on_action(cx.listener(Self::edit_title))
            .on_action(cx.listener(Self::edit_text))
            .on_action(cx.listener(Self::edit_tags))
            .on_action(cx.listener(Self::next_value))
            .on_action(cx.listener(Self::previous_value))
            .size_full()
            .flex()
            .font_family(self.font.clone())
            .text_size(px(13.))
            .text_color(palette.text)
            .child(self.render_list(palette, window, cx))
            .child(self.render_page(palette, window, cx));
        frame::frame(content, palette, window)
    }
}

impl Launcher {
    fn render_list(
        &self,
        palette: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let cards = self.cards();
        let list = if cards.is_empty() && self.searching.is_none() && self.failure.is_none() {
            let query = self.search.read(cx).value();
            let nothing = match (&self.filter, query.trim().is_empty()) {
                (None, true) => "No prompts yet".to_owned(),
                (None, false) => format!("No prompts match “{query}”"),
                (Some(tag), true) => format!("No prompts tagged “{tag}”"),
                (Some(tag), false) => format!("No prompts tagged “{tag}” match “{query}”"),
            };
            div()
                .px(px(9.))
                .pt(px(8.))
                .text_color(palette.secondary)
                .child(nothing)
                .into_any_element()
        } else {
            uniform_list(
                "prompts",
                cards.len(),
                cx.processor(move |this, rows: std::ops::Range<usize>, _, cx| {
                    let cards = this.cards();
                    cards[rows]
                        .iter()
                        .map(|card| this.render_card(*card, palette, cx))
                        .collect()
                }),
            )
            .track_scroll(&self.list)
            .size_full()
            .into_any_element()
        };

        div()
            .w(px(256.))
            .flex_none()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(palette.line)
            .child(
                frame::draggable(div().id("window-buttons"))
                    .h(frame::buttons_height(window))
                    .flex_none(),
            )
            .child(
                frame::draggable(div().id("search-bar"))
                    .key_context("Search")
                    .h(px(46.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .px(px(15.))
                    .text_size(px(14.))
                    .child(icon(SEARCH, palette))
                    .child(
                        div()
                            .flex_1()
                            // Selecting text here must not drag the window along.
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(Input::new(&self.search)),
                    ),
            )
            .when(self.has_tags, |pane| {
                pane.child(self.render_filters(palette, cx))
            })
            .child(
                div()
                    .id("prompt-list")
                    .role(Role::ListBox)
                    .aria_label("Prompts")
                    .flex_1()
                    .min_h_0()
                    .px(px(8.))
                    .child(list),
            )
    }

    /// The tags in one line that scrolls sideways.
    fn render_filters(&self, palette: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("filters")
            .role(Role::Group)
            .aria_label("Filter by tag")
            .h(px(30.))
            .flex_none()
            .flex()
            .items_start()
            .gap(px(4.))
            .px(px(8.))
            .overflow_x_scroll()
            .track_scroll(&self.filter_row)
            .children(self.filters().into_iter().map(|name| {
                let name = SharedString::from(name);
                let on = self.filter.as_deref() == Some(&*name);
                pressable(ElementId::Name(name.clone()), name.clone())
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .h(px(24.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .when(on, |tag| tag.bg(palette.selected))
                    .when(!on, |tag| {
                        tag.text_color(palette.secondary)
                            .hover(|tag| tag.bg(palette.hover))
                    })
                    .child(tag_label(name.clone(), palette))
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        // The first click of a double-click can put another tag under
                        // the mouse.
                        if on || event.click_count() == 1 {
                            let filter = (!on).then(|| name.to_string());
                            this.set_filter(filter, window, cx);
                        }
                    }))
            }))
    }

    fn render_card(&self, card: Card, palette: Palette, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.selected == Some(card);
        let edited = self.drafts.contains_key(&card);
        let copy_keys = self.number(card).map(|number| keys(&number.to_string()));
        let (key, label, snippet) = match self.prompt(card) {
            Some(prompt) => (
                prompt.id.to_string(),
                prompt.label.clone(),
                snippet(
                    &fill(&prompt.body, &prompt.choices, &Picks::new()),
                    prompt.title.is_none(),
                ),
            ),
            None => ("new".to_owned(), "New prompt".to_owned(), {
                let new = self.content(card);
                snippet(&fill(&new.text, &new.choices, &Picks::new()), false)
            }),
        };
        let tags = self.prompt(card).map(|prompt| prompt.tags.join(", "));
        let hint = [
            tags.filter(|tags| !tags.is_empty())
                .map(|tags| format!("Tagged {tags}")),
            edited.then(|| "Edited".to_owned()),
            copy_keys.as_ref().map(|keys| format!("{keys} copies it")),
        ];
        div()
            .id(SharedString::from(key))
            .role(Role::ListBoxOption)
            .aria_label(label.clone())
            .aria_description(hint.into_iter().flatten().collect::<Vec<_>>().join(", "))
            .aria_selected(selected)
            .w_full()
            .h(px(50.))
            .pb(px(1.))
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(1.))
                    .px(px(9.))
                    .rounded(px(8.))
                    .when(selected, |row| row.bg(palette.selected))
                    .when(!selected, |row| row.hover(|row| row.bg(palette.hover)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .line_height(px(18.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(label),
                            )
                            .when(edited, |row| row.child(mark(PENCIL, palette.amber)))
                            .children(copy_keys.map(|keys| {
                                div()
                                    .text_size(px(11.5))
                                    .text_color(palette.secondary)
                                    .child(keys)
                            })),
                    )
                    .child(
                        div()
                            .truncate()
                            .h(px(16.))
                            .line_height(px(16.))
                            .text_size(px(12.))
                            .text_color(palette.secondary)
                            .child(snippet),
                    ),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                // So that the arrow keys and Enter go on from here.
                this.search
                    .update(cx, |search, cx| search.focus(window, cx));
                if this.selected != Some(card) {
                    // Also on the second click of a double-click: the first can make the
                    // list move and put another prompt under the mouse.
                    this.pick(card, window, cx);
                } else if event.click_count() == 2 {
                    this.copy(&Copy, window, cx);
                }
            }))
            .into_any_element()
    }

    fn render_page(
        &self,
        palette: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let corners = frame::window_corners(window);
        let tagging = self.tags.focus_handle(cx).is_focused(window);
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .bg(palette.page)
            .rounded_tr(corners.top_right)
            .rounded_br(corners.bottom_right)
            .child(
                frame::draggable(div().id("page-bar"))
                    .h(px(46.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(2.))
                    .px(px(10.))
                    .when(self.selected.is_some(), |bar| {
                        bar.child(icon_button("delete", "Delete", TRASH, palette).on_click(
                            cx.listener(|this, _, window, cx| this.delete(&Delete, window, cx)),
                        ))
                    })
                    .child(icon_button("new", "New prompt", PLUS, palette).on_click(
                        cx.listener(|this, _, window, cx| this.new_prompt(&NewPrompt, window, cx)),
                    )),
            )
            .map(|page| match self.selected {
                Some(_) => page
                    .child(
                        div()
                            .key_context("Title")
                            .flex_none()
                            .px(px(26.))
                            .pb(px(8.))
                            .text_size(px(20.))
                            .line_height(px(26.))
                            .font_weight(FontWeight::BOLD)
                            .child(Input::new(&self.title)),
                    )
                    .children(self.render_section(palette, window, cx))
                    .child(self.render_text(palette, window, cx))
                    .child(
                        div()
                            .key_context("Tags")
                            .flex_none()
                            .px(px(26.))
                            .pt(px(6.))
                            .pb(px(8.))
                            .line_height(px(20.))
                            .text_color(palette.secondary)
                            .child(Input::new(&self.tags).token(move |tag, _, _| {
                                let selected = tagging && tag.is_selected();
                                tag_label(tag.token().label().clone(), palette).bg(if selected {
                                    palette.highlight
                                } else {
                                    palette.selected
                                })
                            })),
                    ),
                None => page.child(
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(palette.secondary)
                        .when(self.searching.is_none(), |page| {
                            page.child(format!("Press {} to write a new prompt", keys("N")))
                        }),
                ),
            })
            .child(self.render_footer(palette, window, cx))
    }

    fn render_footer(
        &self,
        palette: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let footer = div()
            .min_h(px(44.))
            .py(px(5.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .pl(px(26.))
            .pr(px(9.))
            .border_t_1()
            .border_color(palette.line)
            .text_size(px(12.));

        if self.confirming_delete {
            return footer
                .child(status("Delete for good?".into()))
                .child(
                    button("cancel-delete", "Cancel", "Esc", palette).on_click(
                        cx.listener(|this, _, window, cx| this.cancel(&Cancel, window, cx)),
                    ),
                )
                .child(
                    button("confirm-delete", "Delete", "↵", palette)
                        .text_color(palette.red)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.confirm_delete(&ConfirmDelete, window, cx)
                        })),
                );
        }

        let status = if let Some(failure) = &self.failure {
            status(failure.clone().into())
                .whitespace_normal()
                .line_clamp(3)
                .text_color(palette.red)
        } else if self.editing {
            status("".into())
        } else {
            let copies = self
                .selected
                .and_then(|card| self.prompt(card))
                .map(|prompt| copies(prompt.copy_count));
            status(copies.unwrap_or_default().into()).text_color(palette.secondary)
        };
        // Enter alone copies while you search or fill in a value. In the text it starts a
        // new line.
        let copies = self.search.focus_handle(cx).is_focused(window) || self.filling_in(window, cx);
        let copy_keys = if copies {
            "↵".to_owned()
        } else {
            keys("↵")
        };
        // A click can put another of these buttons under the mouse, and the second click
        // of a double-click wasn't meant for it.
        footer
            .when(self.editing, |footer| {
                let label = match self.unsaved() {
                    Some(_) => "Cancel",
                    None => "Done",
                };
                // Lines the word up with the text above.
                footer
                    .pl(px(17.))
                    .child(
                        button("cancel", label, "Esc", palette).on_click(cx.listener(
                            |this, event: &ClickEvent, window, cx| {
                                if event.click_count() == 1 {
                                    this.cancel(&Cancel, window, cx);
                                }
                            },
                        )),
                    )
            })
            .child(status)
            .when(self.selected.is_some() && !self.editing, |footer| {
                footer.child(
                    button("edit", "Edit", &keys("E"), palette)
                        .on_click(cx.listener(|this, _, window, cx| this.edit(&Edit, window, cx))),
                )
            })
            .when(
                self.selected.is_some_and(|card| self.has_text(card)),
                |footer| {
                    let label = match self.unsaved() {
                        Some(_) => "Save and Copy",
                        None => "Copy",
                    };
                    footer.child(
                        button("copy", label, &copy_keys, palette).on_click(cx.listener(
                            |this, event: &ClickEvent, window, cx| {
                                if event.click_count() == 1 {
                                    this.copy(&Copy, window, cx);
                                }
                            },
                        )),
                    )
                },
            )
    }
}

pub fn style_field<M: InputModeKind>(
    field: &Entity<InputBaseState<M>>,
    caret: Hsla,
    palette: Palette,
    cx: &mut App,
) {
    field.update(cx, |field, _| {
        field.set_editor_style(InputEditorStyle {
            foreground: palette.text,
            muted_foreground: palette.faint,
            selection: palette.highlight,
            caret,
            ..Default::default()
        });
    });
}

fn icon(path: &'static str, palette: Palette) -> impl IntoElement {
    svg()
        .path(path)
        .size(px(16.))
        .flex_none()
        .text_color(palette.secondary)
}

fn mark(path: &'static str, color: Hsla) -> impl IntoElement {
    svg().path(path).size(px(12.)).flex_none().text_color(color)
}

fn tag_label(name: SharedString, palette: Palette) -> gpui::Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(4.))
        .h(px(20.))
        .px(px(6.))
        .rounded(px(6.))
        .text_size(px(12.))
        .child(mark(TAG, palette.secondary))
        .child(name)
}

fn status(text: SharedString) -> gpui::Div {
    div().flex_1().min_w_0().truncate().child(text)
}

pub fn icon_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    path: &'static str,
    palette: Palette,
) -> Stateful<gpui::Div> {
    let label = label.into();
    pressable(id, label.clone())
        .size(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .hover(|button| button.bg(palette.selected))
        .child(icon(path, palette))
        .tooltip(tooltip(label, palette))
}

struct Tooltip(SharedString, Palette);

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let Self(words, palette) = self;
        div().p(px(4.)).child(
            div()
                .max_w(px(320.))
                .px(px(8.))
                .py(px(4.))
                .rounded(px(6.))
                .border_1()
                .border_color(palette.edge)
                .bg(palette.sheet.alpha(1.))
                .text_size(px(12.))
                .text_color(palette.text)
                .child(words.clone()),
        )
    }
}

pub fn tooltip(
    words: impl Into<SharedString>,
    palette: Palette,
) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let words = words.into();
    move |_, cx| cx.new(|_| Tooltip(words.clone(), palette)).into()
}

fn button(
    id: &'static str,
    label: &'static str,
    keys: &str,
    palette: Palette,
) -> Stateful<gpui::Div> {
    pressable(id, label)
        .flex_none()
        .h(px(28.))
        .flex()
        .items_center()
        .gap(px(7.))
        .pl(px(9.))
        .pr(px(6.))
        .rounded(px(7.))
        .hover(|button| button.bg(palette.hover))
        .text_color(palette.text)
        .font_weight(FontWeight::MEDIUM)
        .child(label)
        .child(
            div()
                .h(px(18.))
                .min_w(px(18.))
                .px(px(5.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.))
                .bg(palette.selected)
                .text_size(px(11.))
                .text_color(palette.secondary)
                .child(keys.to_owned()),
        )
}

/// A button that leaves the keyboard focus where it is.
pub fn pressable(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<gpui::Div> {
    let label = label.into();
    div()
        .id(id)
        .debug_selector(|| label.to_string())
        .role(Role::Button)
        .aria_label(label)
        // Otherwise a press here would also drag the window.
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
}

pub fn keys(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⌘{key}")
    } else {
        format!("Ctrl {key}")
    }
}

fn copies(count: i64) -> String {
    match count {
        0 => "Never copied".to_owned(),
        1 => "Copied once".to_owned(),
        count => format!("Copied {count} times"),
    }
}

/// The start of a prompt on one line, without its first line if that is the label.
fn snippet(text: &str, labelled_by_text: bool) -> String {
    let mut text = text.trim_start();
    if labelled_by_text {
        text = text.split_once('\n').map_or("", |(_, rest)| rest);
    }
    let mut snippet = String::new();
    for word in text.split_whitespace() {
        if snippet.len() > SNIPPET_LENGTH {
            break;
        }
        if !snippet.is_empty() {
            snippet.push(' ');
        }
        snippet.push_str(word);
    }
    snippet
}
