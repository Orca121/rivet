//! Git Log filters and branch navigation for both workspace placements.
use super::*;
use gpui::{
    component::{
        input::{Input, InputEvent, InputState},
        menu::{ContextMenuExt, DropdownMenu, PopupMenuItem as Item},
        tooltip::Tooltip,
    },
    AnyElement, Entity, Subscription,
};
use rebased_core::{LogReference, ReferenceKind};
use ui::{message as tr, metrics as m};

pub(super) struct LogUi {
    text: Entity<InputState>,
    branches: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
    branch_search: String,
    show_branches: bool,
    closed_groups: HashSet<String>,
    pub(super) show_details: bool,
    pub(super) tree: bool,
    pub(super) files_open: bool,
    pub(super) summary_height: f32,
    pub(super) summary_drag: Option<(f32, f32)>,
    pub(super) containing: Vec<String>,
    selected: Option<String>,
    containing_task: Option<gpui::Task<()>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    Branch,
    User,
    Date,
    Paths,
}

impl Filter {
    fn selected(self, git: &GitPanel) -> &[String] {
        match self {
            Self::Branch => &git.log_branch_filters,
            Self::User => &git.log_author_filters,
            Self::Paths => &git.log_paths_filter,
            Self::Date => &[],
        }
    }

    fn set(self, git: &mut GitPanel, choice: Option<String>) {
        let target = match self {
            Self::Branch => &mut git.log_branch_filters,
            Self::User => &mut git.log_author_filters,
            Self::Paths => &mut git.log_paths_filter,
            Self::Date => return,
        };
        if let Some(choice) = choice {
            if let Some(index) = target.iter().position(|v| v == &choice) {
                target.remove(index);
            } else {
                target.push(choice);
            }
        } else {
            target.clear();
        }
        git.reload_log_query();
    }

    fn title(self) -> &'static str {
        tr(match self {
            Self::Branch => "filter.branch",
            Self::User => "filter.user",
            Self::Date => "filter.date",
            Self::Paths => "filter.paths",
        })
    }
}

const DATES: [(&str, Option<u32>); 5] = [
    ("any", None),
    ("date.day", Some(1)),
    ("date.week", Some(7)),
    ("date.month", Some(30)),
    ("date.year", Some(365)),
];

fn branch_choice(reference: &LogReference) -> String {
    if reference.kind == ReferenceKind::Local {
        reference.name.clone()
    } else {
        reference.refname.clone()
    }
}

fn strip_ref(name: &str) -> &str {
    ["refs/heads/", "refs/remotes/", "refs/tags/"]
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))
        .unwrap_or(name)
}

fn filter_options(git: &GitPanel, filter: Filter) -> Vec<String> {
    let mut values = filter.selected(git).to_vec();
    match filter {
        Filter::Branch => values.extend(git.log_refs.iter().map(branch_choice)),
        Filter::User => values.extend(git.commits.iter().map(|c| c.author_name.clone())),
        Filter::Paths => {
            if let Some(detail) = &git.detail {
                values.extend(detail.changed_paths.iter().cloned());
            }
            values.extend(git.status.iter().map(|s| s.path.clone()));
            values.extend(git.project_files.iter().take(300).cloned());
        }
        Filter::Date => {}
    }
    values.sort();
    values.dedup();
    values
}

impl RootView {
    pub(super) fn sync_log_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.surface, Surface::CommitLog | Surface::Status | Surface::CommitDiff) {
            return;
        }
        if self.log_ui.is_none() {
            let value = self.git.log_filter.clone().unwrap_or_default();
            let text = cx.new(|cx| InputState::new(window, cx).placeholder(tr("preview.input")).default_value(value));
            let branches = cx.new(|cx| InputState::new(window, cx).placeholder(tr("branch.search")));
            let changed = cx.subscribe_in(&text, window, |this, state, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    let value = state.read(cx).value().to_string();
                    this.git.apply_log_filter(&value);
                    this.log_focused = true;
                    this.surface = Surface::CommitLog;
                    window.focus(&this.focus_handle, cx);
                    cx.notify();
                }
                InputEvent::Change if state.read(cx).value().is_empty() && this.git.log_filter.is_some() => {
                    this.git.apply_log_filter("");
                    cx.notify();
                }
                _ => {}
            });
            let searched = cx.subscribe(&branches, |this, state, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    if let Some(ui) = &mut this.log_ui {
                        ui.branch_search = state.read(cx).value().to_lowercase();
                    }
                    cx.notify();
                }
            });
            self.log_ui = Some(LogUi {
                text,
                branches,
                _subscriptions: vec![changed, searched],
                branch_search: String::new(),
                show_branches: self.log_layout == LogLayout::ToolWindow,
                closed_groups: HashSet::new(),
                show_details: true,
                tree: true,
                files_open: true,
                summary_height: 220.0,
                summary_drag: None,
                containing: Vec::new(),
                selected: None,
                containing_task: None,
            });
        }
        let ui = self.log_ui.as_mut().unwrap();
        let oid = self.git.detail.as_ref().map(|d| d.summary.oid.clone());
        if ui.selected != oid {
            ui.selected = oid.clone();
            self.detail_selected = None;
            self.detail_expanded.clear();
            ui.containing.clear();
            ui.containing_task = None;
            ui.files_open = true;
            if let (Some(session), Some(oid)) = (self.git.session.clone(), oid) {
                ui.containing_task = Some(cx.spawn(async move |owner, cx| {
                    cx.background_executor().timer(std::time::Duration::from_millis(180)).await;
                    let target = oid.clone();
                    let result = cx
                        .background_executor()
                        .spawn(async move { session.containing_branches(&target) })
                        .await;
                    let _ = owner.update(cx, |this, cx| {
                        if let Some(ui) = &mut this.log_ui {
                            if ui.selected.as_ref() == Some(&oid) {
                                ui.containing = result.unwrap_or_default();
                                cx.notify();
                            }
                        }
                    });
                }));
            }
        }
    }

    pub(super) fn focus_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.log_speed_search.clear();
        if let Some(ui) = &self.log_ui {
            ui.text.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            });
        }
    }

    pub(super) fn log_input_active(&self, window: &Window, cx: &App) -> bool {
        self.log_ui.as_ref().is_some_and(|ui| {
            [&ui.text, &ui.branches]
                .iter()
                .any(|input| input.read(cx).focus_handle(cx).is_focused(window))
        })
    }

    fn log_filter_menu(&self, filter: Filter, cx: &mut Context<Self>) -> AnyElement {
        let owner = cx.weak_entity();
        let selected = filter.selected(&self.git);
        let title = if filter == Filter::Date {
            DATES.iter().find_map(|(name, d)| {
                if d.is_some() && self.git.log_since_days == *d {
                    Some(tr(name).to_string())
                } else {
                    None
                }
            })
        } else {
            selected.first().map(|value| {
                let name = strip_ref(value);
                if selected.len() > 1 {
                    format!("{name} +{}", selected.len() - 1)
                } else {
                    name.into()
                }
            })
        };
        let active = title.is_some();
        let text = title.unwrap_or_else(|| filter.title().into());
        shell::trigger(filter.title(), filter.title())
            .px(px(3.0))
            .h(px(m::LOG_ROW))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_size(px(m::BODY))
                    .text_color(rgb(if active { ui::fg() } else { ui::muted() }))
                    .child(div().max_w(px(100.0)).truncate().child(text))
                    .child(ui::tinted_icon("icons/chevronDown.svg", 12.0, ui::palette().icon)),
            )
            .dropdown_menu(move |menu, _, cx| {
                let Some(root) = owner.upgrade() else {
                    return menu;
                };
                let git = &root.read(cx).git;
                let mut menu = menu.min_w(px(192.0));
                if filter == Filter::Date {
                    for (key, days) in DATES {
                        let apply = owner.clone();
                        menu = menu.item(Item::new(tr(key)).checked(git.log_since_days == days).on_click(move |_, _, cx| {
                            let _ = apply.update(cx, |this, cx| {
                                this.git.log_since_days = days;
                                this.git.reload_log_query();
                                cx.notify();
                            });
                        }));
                    }
                } else {
                    let reset = owner.clone();
                    menu = menu
                        .item(
                            Item::new(tr("any"))
                                .checked(filter.selected(git).is_empty())
                                .on_click(move |_, _, cx| {
                                    let _ = reset.update(cx, |this, cx| {
                                        filter.set(&mut this.git, None);
                                        cx.notify();
                                    });
                                }),
                        )
                        .separator();
                    for value in filter_options(git, filter) {
                        let apply = owner.clone();
                        menu = menu.item(
                            Item::new(strip_ref(&value).to_string())
                                .checked(filter.selected(git).contains(&value))
                                .on_click(move |_, _, cx| {
                                    let _ = apply.update(cx, |this, cx| {
                                        filter.set(&mut this.git, Some(value.clone()));
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                }
                menu
            })
            .into_any_element()
    }

    fn log_toolbar(&self, ui: &LogUi, cx: &mut Context<Self>) -> AnyElement {
        let suffix = div()
            .flex()
            .items_center()
            .gap(px(1.0))
            .child(
                ui::chip(".*", self.git.log_regex)
                    .px(px(3.0))
                    .tooltip(|w, cx| Tooltip::new(tr("regex")).build(w, cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.git.log_regex = !this.git.log_regex;
                        this.git.reload_log_query();
                        cx.notify();
                    })),
            )
            .child(
                ui::chip("Cc", self.git.log_match_case)
                    .px(px(3.0))
                    .tooltip(|w, cx| Tooltip::new(tr("case")).build(w, cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.git.log_match_case = !this.git.log_match_case;
                        this.git.reload_log_query();
                        cx.notify();
                    })),
            );
        let owner = cx.weak_entity();
        let refs = self.log_show_refs;
        let branches = ui.show_branches;
        let details = ui.show_details;
        let clear = !self.git.log_branch_filters.is_empty()
            || !self.git.log_author_filters.is_empty()
            || !self.git.log_paths_filter.is_empty()
            || self.git.log_filter.is_some()
            || self.git.log_since_days.is_some();
        let view_options = shell::trigger("log-view", tr("view.options"))
            .px_1()
            .child(ui::icon("icons/moreHorizontal.svg"))
            .dropdown_menu_with_anchor(gpui::Anchor::TopRight, move |menu, _, _| {
                let labels = owner.clone();
                let tree = owner.clone();
                let show = owner.clone();
                menu.item(Item::new(tr("show.refs")).checked(refs).on_click(move |_, _, cx| {
                    let _ = labels.update(cx, |this, cx| {
                        this.log_show_refs = !this.log_show_refs;
                        cx.notify();
                    });
                }))
                .item(Item::new(tr("show.branches")).checked(branches).on_click(move |_, _, cx| {
                    let _ = tree.update(cx, |this, cx| this.switch_branches(cx));
                }))
                .item(Item::new(tr("show.details")).checked(details).on_click(move |_, _, cx| {
                    let _ = show.update(cx, |this, cx| {
                        if let Some(ui) = &mut this.log_ui {
                            ui.show_details = !ui.show_details;
                        }
                        cx.notify();
                    });
                }))
            });
        let field = div().w(px(219.0)).min_w(px(92.0)).max_w(gpui::relative(0.4)).child(
            Input::new(&ui.text)
                .prefix(ui::icon("icons/search.svg"))
                .suffix(suffix)
                .cleanable(true)
                .h(px(m::CONTROL))
                .text_size(px(m::BODY))
                .bg(rgb(ui::panel())),
        );
        let mut bar = div()
            .flex()
            .items_center()
            .w_full()
            .h(px(m::ACTION_BAR))
            .flex_none()
            .min_w_0()
            .pl(px(4.0))
            .pr(px(6.0))
            .gap(px(3.0))
            .overflow_hidden()
            .child(field);
        for filter in [Filter::Branch, Filter::User, Filter::Date, Filter::Paths] {
            bar = bar.child(self.log_filter_menu(filter, cx));
        }
        bar.when(clear, |el| {
            el.child(
                ui::action("log-clear", "icons/close.svg", tr("clear.filters"), false).on_click(cx.listener(|this, _, window, cx| {
                    this.git.clear_log_filter();
                    if let Some(ui) = &this.log_ui {
                        ui.text.update(cx, |s, cx| s.set_value("", window, cx));
                    }
                    cx.notify();
                })),
            )
        })
        .child(div().flex_1())
        .child(
            ui::action(
                "log-refresh",
                "icons/refresh.svg",
                {
                    let (first, last) = self
                        .log_table
                        .as_ref()
                        .map(|table| {
                            let page = table.read(cx);
                            window_labels(page.total, page.log_start, page.commits.len())
                        })
                        .unwrap_or_default();
                    format!("{}  {first}–{last} / {}", tr("refresh"), self.git.log_total)
                },
                false,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.git.load_branches();
                this.git.refresh();
                cx.notify();
            })),
        )
        .child(view_options)
        .child(
            ui::action("log-search", "icons/search.svg", tr("log.search"), false)
                .on_click(cx.listener(|this, _, window, cx| this.focus_filter(window, cx))),
        )
        .into_any_element()
    }

    fn switch_branches(&mut self, cx: &mut Context<Self>) {
        if let Some(ui) = &mut self.log_ui {
            ui.show_branches = !ui.show_branches;
        }
        cx.notify();
    }

    fn branch_rail(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .h_full()
            .flex_none()
            .w(px(38.0))
            .items_center()
            .border_r_1()
            .border_color(rgb(ui::border()))
            .child(
                ui::interactive("expand-branches")
                    .flex_col()
                    .w(px(30.0))
                    .py(px(9.0))
                    .gap(px(9.0))
                    .tooltip(|window, cx| Tooltip::new(tr("show.branches")).build(window, cx))
                    .child(ui::icon("icons/chevronRight.svg"))
                    .child(
                        gpui::svg()
                            .path("icons/branchesRail.svg")
                            .w(px(16.0))
                            .h(px(56.0))
                            .text_color(rgb(ui::fg())),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.switch_branches(cx))),
            )
            .into_any_element()
    }

    fn branch_column(&self, ui: &LogUi, cx: &mut Context<Self>) -> AnyElement {
        if !ui.show_branches {
            return self.branch_rail(cx);
        }
        let mut body = div().id("log-branches-tree").flex_1().min_h_0().overflow_y_scroll().px_1();
        let needle = &ui.branch_search;
        let owner = cx.weak_entity();
        let current = self.git.branches.iter().find(|b| b.current);
        if let Some(branch) = current.filter(|b| b.name.to_lowercase().contains(needle)) {
            let name = branch.name.clone();
            body = body.child(
                ui::interactive("log-head")
                    .w_full()
                    .justify_start()
                    .h(px(m::TREE_ROW))
                    .px_1()
                    .gap_1()
                    .child(ui::icon("icons/branch.svg"))
                    .child(tr("branch.head"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.git.browse_log_branch(&name);
                        cx.notify();
                    })),
            );
        }
        for (kind, key) in [
            (ReferenceKind::Local, "branch.local"),
            (ReferenceKind::Remote, "branch.remote"),
            (ReferenceKind::Tag, "tags"),
        ] {
            let refs: Vec<_> = self
                .git
                .log_refs
                .iter()
                .filter(|r| r.kind == kind && r.name.to_lowercase().contains(needle))
                .collect();
            if refs.is_empty() {
                continue;
            }
            let closed = ui.closed_groups.contains(key) && needle.is_empty();
            body = body.child(
                ui::interactive(key)
                    .w_full()
                    .justify_start()
                    .h(px(m::TREE_ROW))
                    .gap_1()
                    .child(ui::icon(if closed {
                        "icons/chevronRight.svg"
                    } else {
                        "icons/chevronDown.svg"
                    }))
                    .child(ui::icon("icons/folder.svg"))
                    .child(tr(key))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(ui) = &mut this.log_ui {
                            if !ui.closed_groups.remove(key) {
                                ui.closed_groups.insert(key.into());
                            }
                        }
                        cx.notify();
                    })),
            );
            if closed {
                continue;
            }
            for reference in refs {
                let choice = branch_choice(reference);
                let active = self.git.log_branch_filters.contains(&choice);
                let name = reference.name.clone();
                let local = kind == ReferenceKind::Local;
                let is_current = local && current.is_some_and(|b| b.refname == reference.refname);
                let change = owner.clone();
                let toggle = choice.clone();
                let row = ui::interactive(reference.refname.clone())
                    .h(px(m::TREE_ROW))
                    .w_full()
                    .justify_start()
                    .gap_1()
                    .pl(px(24.0))
                    .when(active, |el| el.bg(rgb(ui::selection())))
                    .child(ui::icon(if local { "icons/branch.svg" } else { "icons/refMarker.svg" }))
                    .child(
                        div()
                            .truncate()
                            .when(is_current, |el| el.font_weight(gpui::FontWeight::SEMIBOLD))
                            .child(name.clone()),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if active {
                            Filter::Branch.set(&mut this.git, Some(toggle.clone()));
                        } else {
                            this.git.browse_log_branch(&toggle);
                        }
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    }))
                    .context_menu(move |menu, _, _| {
                        let pick = choice.clone();
                        let display = change.clone();
                        let checkout = change.clone();
                        let target = name.clone();
                        let menu = menu.item(Item::new(tr("branch.show")).on_click(move |_, _, cx| {
                            let _ = display.update(cx, |this, cx| {
                                this.git.browse_log_branch(&pick);
                                cx.notify();
                            });
                        }));
                        if local && !is_current {
                            menu.item(Item::new(tr("checkout")).on_click(move |_, _, cx| {
                                let _ = checkout.update(cx, |this, cx| {
                                    this.git.switch_to_branch(&target);
                                    cx.notify();
                                });
                            }))
                        } else {
                            menu
                        }
                    });
                body = body.child(row);
            }
        }
        div()
            .flex()
            .flex_col()
            .w(px(210.0))
            .max_w(gpui::relative(0.29))
            .h_full()
            .flex_none()
            .overflow_hidden()
            .border_r_1()
            .border_color(rgb(ui::border()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(m::ACTION_BAR))
                    .px_1()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&ui.branches).prefix(ui::icon("icons/search.svg")).cleanable(true)),
                    )
                    .child(
                        ui::action("collapse-branches", "icons/chevronLeft.svg", tr("hide.branches"), false)
                            .on_click(cx.listener(|this, _, _, cx| this.switch_branches(cx))),
                    ),
            )
            .child(body)
            .into_any_element()
    }

    pub(super) fn commit_log_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(ui) = &self.log_ui else {
            return div().into_any_element();
        };
        let Some(table) = &self.log_table else {
            return div().into_any_element();
        };
        let rows = div()
            .flex()
            .flex_col()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .child(self.log_toolbar(ui, cx))
            .child(table.clone())
            .when(!self.log_speed_search.is_empty(), |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px(42.0))
                        .right(px(16.0))
                        .rounded(px(m::RADIUS))
                        .border_1()
                        .border_color(rgb(ui::accent()))
                        .bg(rgb(ui::panel()))
                        .px_2()
                        .py_1()
                        .child(self.log_speed_search.clone()),
                )
            });
        div()
            .flex()
            .size_full()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .bg(rgb(ui::panel()))
            .child(self.branch_column(ui, cx))
            .child(rows)
            .when(ui.show_details, |pane| {
                pane.child(ui::splitter(
                    "split-log-detail",
                    ui::SplitHandle,
                    cx.listener(|this, event, _, _| this.start_split(event)),
                    cx.listener(|this, event: &gpui::DragMoveEvent<ui::SplitHandle>, _, cx| this.drag_split(&event.event, cx)),
                ))
                .child(self.log_details(ui, cx))
            })
            .into_any_element()
    }
}
