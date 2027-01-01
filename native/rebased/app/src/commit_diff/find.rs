//! Search in the active revision. Each Diff viewer owns its query and selection.
mod bar;
mod query;

use super::*;
use gpui::{
    component::input::{Input, InputEvent, InputState},
    Entity, Subscription, Task,
};
use query::{Matches, Options};
use selection::{Position, Selection};
use std::sync::Weak;

pub(super) struct Find {
    input: Entity<InputState>,
    _events: Subscription,
    visible: bool,
    page: Weak<RowPage>,
    unified: bool,
    side: usize,
    original: Option<Selection>,
    start: Position,
    options: Options,
    matches: Matches,
    mapped: std::rc::Weak<Layout>,
    markers: Rc<[(usize, usize)]>,
    current: Option<usize>,
    invalid: bool,
    expanding: bool,
    task: Option<Task<()>>,
}

fn start(view: &Viewer, side: usize) -> (Position, Option<Selection>) {
    if let Some(selection) = view.selection.get().filter(|s| s.side == side) {
        return (selection.endpoints().0, Some(selection));
    }
    (
        Position {
            source: view.cursor.get(),
            byte: 0,
        },
        None,
    )
}

impl Find {
    fn new(view: &Rc<Viewer>, data: &Layout, window: &mut Window, cx: &mut Context<RootView>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(tr("diff.find.hint")));
        let weak = Rc::downgrade(view);
        let events = cx.subscribe_in(&input, window, move |_, _, event: &InputEvent, _, cx| {
            let Some(view) = weak.upgrade() else { return };
            let Some(data) = view.current() else { return };
            let mut state = view.find.borrow_mut();
            let Some(find) = state.as_mut().filter(|f| f.visible) else { return };
            match event {
                InputEvent::Change => {
                    find.options.all = false;
                    find.search(&view, &data, cx);
                }
                InputEvent::PressEnter { shift, .. } => find.navigate(&view, &data, !shift),
                _ => return,
            }
            cx.notify();
        });
        Self {
            input,
            _events: events,
            visible: true,
            page: Arc::downgrade(&data.page),
            unified: data.format.options.unified,
            side: view.side.get(),
            original: None,
            start: start(view, view.side.get()).0,
            options: Options::default(),
            matches: Matches::default(),
            mapped: std::rc::Weak::new(),
            markers: Rc::default(),
            current: None,
            invalid: false,
            expanding: false,
            task: None,
        }
    }

    fn reset_scope(&mut self, view: &Viewer, data: &Layout) {
        self.page = Arc::downgrade(&data.page);
        self.unified = data.format.options.unified;
        self.side = view.side.get();
        (self.start, self.original) = start(view, self.side);
        self.options.all = false;
        self.options.within = self.original.is_some_and(|s| s.anchor.source != s.head.source);
    }

    fn same_page(&self, data: &Layout) -> bool {
        self.page.as_ptr() == Arc::as_ptr(&data.page) && self.unified == data.format.options.unified
    }

    fn search(&mut self, view: &Rc<Viewer>, data: &Layout, cx: &mut Context<RootView>) {
        self.matches = Matches::default();
        self.mapped = std::rc::Weak::new();
        self.markers = Rc::default();
        self.current = None;
        self.invalid = false;
        self.expanding = false;
        self.task = None;
        let query = self.input.read(cx).value();
        if query.is_empty() {
            self.restore(view);
            return;
        }
        let weak = Rc::downgrade(view);
        let page = data.page.clone();
        let (side, unified, options, original) = (self.side, self.unified, self.options, self.original);
        self.task = Some(cx.spawn(async move |owner, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(70)).await;
            let result = cx
                .background_executor()
                .spawn(async move { Matches::search(&page, unified, side, &query, options, original) })
                .await;
            let _ = owner.update(cx, |_, cx| {
                let Some(view) = weak.upgrade() else { return };
                let Some(data) = view.current() else { return };
                let mut state = view.find.borrow_mut();
                let Some(find) = state.as_mut().filter(|f| f.visible && f.same_page(&data)) else {
                    return;
                };
                find.task = None;
                find.invalid = result.is_err();
                find.matches = result.unwrap_or_default();
                find.current = find.matches.initial(find.start);
                find.reveal(&view, &data);
                cx.notify();
            });
        }));
    }

    fn restore(&self, view: &Viewer) {
        view.clear_text();
        view.selection.set(self.original);
        view.select_change(self.original.map_or(self.start.source, |s| s.head.source));
    }

    fn reveal(&mut self, view: &Viewer, data: &Layout) {
        self.expanding = false;
        let Some(hit) = self.current.and_then(|i| self.matches.hits.get(i)).copied() else {
            self.restore(view);
            return;
        };
        let first = data.locate(self.side, hit.anchor.source);
        for row in data.lines[self.side].iter().skip(first).take_while(|r| r.source <= hit.head.source) {
            if matches!(row.content, Content::Fold(_)) {
                view.expand(row.source);
                self.expanding = true;
            }
        }
        if !self.expanding {
            view.reveal_match(data, hit);
        }
    }

    fn navigate(&mut self, view: &Viewer, data: &Layout, forward: bool) {
        if self.matches.hits.is_empty() {
            return;
        }
        let at = start(view, self.side).0;
        self.current = self.matches.step(at, forward);
        self.reveal(view, data);
    }

    fn focus(&self, window: &mut Window, cx: &mut Context<RootView>) {
        self.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }
}

impl Viewer {
    fn close_find(&self, window: &mut Window, cx: &mut Context<RootView>) {
        if let Some(find) = self.find.borrow_mut().as_mut() {
            find.visible = false;
            find.task = None;
            find.expanding = false;
        }
        window.focus(self.text_focus(self.side.get(), cx), cx);
        cx.notify();
    }

    pub(super) fn find_markers(&self, side: usize, data: &Rc<Layout>) -> Option<Rc<[(usize, usize)]>> {
        let mut state = self.find.borrow_mut();
        let find = state
            .as_mut()
            .filter(|f| f.visible && f.side == side && !f.matches.truncated && !f.matches.hits.is_empty())?;
        if find.mapped.as_ptr() != Rc::as_ptr(data) {
            let mut points = Vec::new();
            for (i, hit) in find.matches.hits.iter().enumerate() {
                let row = hit.first_row(data);
                if points.last().is_none_or(|&(line, _)| line != row) {
                    points.push((row, i));
                }
            }
            find.markers = points.into();
            find.mapped = Rc::downgrade(data);
        }
        Some(find.markers.clone())
    }

    pub(super) fn jump_to_match(&self, data: &Layout, index: usize) {
        if let Some(find) = self.find.borrow_mut().as_mut().filter(|f| f.visible && f.same_page(data)) {
            if let Some(hit) = find.matches.hits.get(index) {
                self.lists[find.side].scroll_to_item_strict(hit.first_row(data), ScrollStrategy::Center);
                find.current = Some(index);
                find.reveal(self, data);
            }
        }
    }

    pub(super) fn current_match(&self) -> Option<Selection> {
        let state = self.find.borrow();
        let find = state.as_ref().filter(|f| f.visible)?;
        find.matches.hits.get(find.current?).copied()
    }

    pub(super) fn find_ranges(&self, side: usize, row: &layout::Line, map: &selection::DisplayMap) -> Vec<std::ops::Range<usize>> {
        self.find
            .borrow()
            .as_ref()
            .filter(|f| f.visible && f.side == side && !f.matches.truncated)
            .map_or_else(Vec::new, |f| f.matches.ranges(row, side, map))
    }

    pub(super) fn open_find(self: &Rc<Self>, window: &mut Window, cx: &mut Context<RootView>) {
        let Some(data) = self.current() else { return };
        self.overflow.set(false);
        let mut state = self.find.borrow_mut();
        let find = state.get_or_insert_with(|| Find::new(self, &data, window, cx));
        find.visible = true;
        find.reset_scope(self, &data);
        if let Some(selected) = find.original.filter(|s| s.anchor != s.head && s.anchor.source == s.head.source) {
            let value = selected.copy(&data);
            let text = if find.options.regex { regex::escape(&value) } else { value };
            find.input.update(cx, |input, cx| input.set_value(text, window, cx));
        }
        find.focus(window, cx);
        find.search(self, &data, cx);
        cx.notify();
    }

    fn step_find(self: &Rc<Self>, forward: bool, window: &mut Window, cx: &mut Context<RootView>) {
        let Some(data) = self.current() else { return };
        if let Some(find) = self
            .find
            .borrow_mut()
            .as_mut()
            .filter(|f| f.side == self.side.get() && f.same_page(&data) && (f.visible || !f.matches.hits.is_empty()))
        {
            find.navigate(self, &data, forward);
            cx.notify();
            return;
        }
        self.open_find(window, cx);
    }
}

impl RootView {
    pub(crate) fn diff_edit(&self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(view) = self.active_diff() else { return false };
        let side = view.side.get();
        match key {
            "diff.find" => view.open_find(window, cx),
            "menu.copy" => {
                if let Some(text) = view.copy_text(side) {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                }
            }
            "menu.select" => {
                view.select_all_text(side);
                window.focus(view.text_focus(side, cx), cx);
                cx.notify();
            }
            _ => return false,
        }
        true
    }

    pub(crate) fn diff_find_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(view) = self.active_diff().cloned() else { return false };
        if self.input.is_some() || ui::popup_open(window) {
            return false;
        }
        if event.keystroke.key == "escape" && view.overflow.replace(false) {
            cx.notify();
            cx.stop_propagation();
            return true;
        }
        let (visible, focused) = view.find.borrow().as_ref().map_or((false, false), |find| {
            (
                find.visible,
                find.visible && find.input.read(cx).focus_handle(cx).is_focused(window),
            )
        });
        if !(focused || self.focus_handle.is_focused(window) || view.text_focused(window, cx)) {
            return false;
        }
        let mods = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        let action = self.shortcut_action(event, cx);
        if !matches!(action, Some("diff.next" | "diff.previous")) && view.crossing.cancel() {
            cx.notify();
            if key == "escape" {
                cx.stop_propagation();
                return true;
            }
        }
        match (mods.secondary(cx), mods.alt, mods.shift, key) {
            (false, false, false, "escape") if visible => view.close_find(window, cx),
            (false, true, false, "f3") => view.open_find(window, cx),
            (true, false, shift, "l") if visible && matches!(action, None | Some("log.filter")) => {
                view.step_find(!shift, window, cx);
            }
            _ => match action {
                Some("diff.find") if focused => {
                    if let Some(find) = view.find.borrow().as_ref() {
                        find.focus(window, cx);
                    }
                }
                Some("diff.find") => view.open_find(window, cx),
                Some("diff.find.next") => view.step_find(true, window, cx),
                Some("diff.find.previous") => view.step_find(false, window, cx),
                _ => return focused,
            },
        }
        cx.stop_propagation();
        true
    }
}
