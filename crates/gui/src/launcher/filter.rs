//! Listing only the prompts with one tag.

use std::{cmp::Reverse, collections::BTreeMap};

use gpui::{App, Context, Window};

use super::{Card, Launcher, NextTag, PreviousTag};
use crate::cli::Prompt;

impl Launcher {
    fn passes_filter(&self, prompt: &Prompt) -> bool {
        self.filter
            .as_ref()
            .is_none_or(|tag| prompt.tags.contains(tag))
    }

    pub(super) fn best(&self) -> Option<Card> {
        let mut prompts = self.prompts.iter();
        let best = prompts.find(|prompt| self.passes_filter(prompt))?;
        Some(Card::Saved(best.id))
    }

    /// The prompts in the list, top to bottom. The one you are on stays when you take
    /// away the tag you filter by.
    pub(super) fn listed(&self) -> impl Iterator<Item = &Prompt> {
        self.prompts.iter().filter(|prompt| {
            self.passes_filter(prompt) || self.selected == Some(Card::Saved(prompt.id))
        })
    }

    /// The tags to filter by: those of the prompts found, most common first.
    pub(super) fn filters(&self) -> Vec<String> {
        let mut counts = BTreeMap::<&String, usize>::new();
        for tag in self.prompts.iter().flat_map(|prompt| &prompt.tags) {
            *counts.entry(tag).or_default() += 1;
        }
        let mut filters: Vec<_> = counts.into_iter().collect();
        filters.sort_by_key(|(_, count)| Reverse(*count));
        let mut filters: Vec<_> = filters.into_iter().map(|(tag, _)| tag.clone()).collect();
        // You have to see the one that is on to turn it off.
        if let Some(tag) = self.filter.as_ref().filter(|tag| !filters.contains(tag)) {
            filters.insert(0, tag.clone());
        }
        filters
    }

    /// Call when the prompts found or their tags have changed.
    pub(super) fn update_filters(&mut self, cx: &App) {
        let tagged = self.prompts.iter().any(|prompt| !prompt.tags.is_empty());
        let searching = !self.search.read(cx).value().trim().is_empty();
        self.has_tags = tagged || self.has_tags && searching;
        if !self.has_tags {
            self.filter = None;
        }
        self.scroll_to_filter();
    }

    fn scroll_to_filter(&self) {
        let Some(filter) = &self.filter else {
            return;
        };
        if let Some(place) = self.filters().iter().position(|tag| tag == filter) {
            self.filter_row.scroll_to_item(place);
        }
    }

    pub(super) fn set_filter(
        &mut self,
        tag: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.filter = tag;
        self.failure = None;
        self.confirming_delete = false;
        let stays = match self.selected {
            Some(Card::New) => true,
            Some(card) => self.prompt(card).is_some_and(|it| self.passes_filter(it)),
            None => false,
        };
        if stays {
            self.scroll_to_selected();
        } else {
            self.select(self.best(), window, cx);
        }
        // So that the arrow keys and Enter go on from here.
        self.search
            .update(cx, |search, cx| search.focus(window, cx));
        cx.notify();
    }

    pub(super) fn next_tag(&mut self, _: &NextTag, window: &mut Window, cx: &mut Context<Self>) {
        self.step_filter(|place, places| (place + 1) % places, window, cx);
    }

    pub(super) fn previous_tag(
        &mut self,
        _: &PreviousTag,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_filter(|place, places| (place + places - 1) % places, window, cx);
    }

    fn step_filter(
        &mut self,
        step: impl FnOnce(usize, usize) -> usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Between the last tag and the first there is no filter.
        let mut places = vec![None];
        places.extend(self.filters().into_iter().map(Some));
        if places.len() == 1 {
            return;
        }
        let place = places.iter().position(|tag| *tag == self.filter);
        let place = step(place.unwrap_or_default(), places.len());
        self.set_filter(places.swap_remove(place), window, cx);
        self.scroll_to_filter();
    }
}
