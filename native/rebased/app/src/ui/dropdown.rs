use gpui::component::{button::Button, menu::PopupMenu};
use gpui::{
    px, Anchor, AnyElement, App, Bounds, Context, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels,
    Window,
};
use gpui::{InteractiveElement, ParentElement, Styled};

pub(crate) trait DropdownMenu: Sized {
    fn dropdown_menu(self, build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static) -> MenuScope {
        self.dropdown_menu_with_anchor(Anchor::TopLeft, build)
    }

    fn dropdown_menu_with_anchor(
        self,
        anchor: Anchor,
        build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> MenuScope;
}

pub(crate) trait ContextMenuExt: InteractiveElement + ParentElement + Styled + IntoElement + Sized + 'static {
    #[track_caller]
    fn context_menu(self, build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static) -> MenuScope {
        MenuScope::new(gpui::component::menu::ContextMenuExt::context_menu(self, build))
    }
}

impl<E: InteractiveElement + ParentElement + Styled + IntoElement + 'static> ContextMenuExt for E {}

pub(crate) struct MenuScope {
    child: AnyElement,
    rem: Pixels,
}

impl DropdownMenu for Button {
    fn dropdown_menu_with_anchor(
        self,
        anchor: Anchor,
        build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> MenuScope {
        MenuScope::new(gpui::component::menu::DropdownMenu::dropdown_menu_with_anchor(self, anchor, build))
    }
}

impl MenuScope {
    pub(crate) fn new(child: impl IntoElement) -> Self {
        // PopupMenu uses GPUI text_sm (0.875 rem) for items, groups and submenus.
        Self {
            child: child.into_any_element(),
            rem: px(super::body() / 0.875),
        }
    }
}

impl Element for MenuScope {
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
