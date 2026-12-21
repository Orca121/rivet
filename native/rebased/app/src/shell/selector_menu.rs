use super::*;
use gpui::{AnyElement, Element, GlobalElementId, InspectorElementId, LayoutId, Pixels};

pub(super) fn recent_project(path: &Path) -> Item {
    let full = path.display().to_string();
    let label = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| full.clone());
    let detail = full.clone();
    Item::element(move |_, _| {
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .max_w(px(340.))
            .py(px(4.))
            .font_family(ui::font())
            .child(div().truncate().text_size(px(ui::body())).child(label.clone()))
            .when(detail != label, |row| {
                row.child(
                    div()
                        .truncate()
                        .text_size(px(ui::small()))
                        .text_color(rgb(ui::muted()))
                        .child(detail.clone()),
                )
            })
    })
    .accessibility_label(full)
}

pub(super) struct SelectorMenu {
    child: AnyElement,
    rem: Pixels,
}

impl SelectorMenu {
    pub(super) fn new(child: impl IntoElement) -> Self {
        // PopupMenu uses GPUI text_sm (0.875 rem) for items, groups and submenus.
        Self {
            child: child.into_any_element(),
            rem: px(ui::body() / 0.875),
        }
    }
}

impl Element for SelectorMenu {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let id = window.with_rem_size(Some(self.rem), |window| self.child.request_layout(window, cx));
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_rem_size(Some(self.rem), |window| self.child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_rem_size(Some(self.rem), |window| self.child.paint(window, cx));
    }
}
