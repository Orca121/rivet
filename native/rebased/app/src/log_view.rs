//! Git Log filters and branch navigation for both workspace placements.
use super::*;
use gpui::{
    component::{
        input::{Input, InputEvent, InputState},
        menu::{PopupMenu, PopupMenuItem as Item},
        tooltip::Tooltip,
    },
    AnyElement, Entity, Subscription,
};
use rebased_core::repo::LogTarget;
use rebased_core::{LogReference, ReferenceKind};
use ui::{message as tr, metrics as m, ContextMenuExt, DropdownMenu};

#[derive(Default)]
pub(super) struct PaneExtents {
    pub(super) branches: std::cell::Cell<f32>,
    pub(super) details: std::cell::Cell<f32>,
    pub(super) summary: std::cell::Cell<f32>,
    pub(super) preview: std::cell::Cell<f32>,
}

pub(super) struct LogUi {
    pub(super) extents: Rc<PaneExtents>,
    compact_filters: bool,
    text: Entity<InputState>,
    branches: Entity<InputState>,
    jump: Entity<InputState>,
    jump_open: bool,
    jump_status: Option<&'static str>,
    jump_task: Option<gpui::Task<()>>,
    _subscriptions: Vec<Subscription>,
    branch_search: String,
    closed_groups: HashSet<String>,
    pub(super) tree: bool,
    pub(super) files_open: bool,
    pub(super) containing: Vec<String>,
    selected: Option<(PathBuf, String)>,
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

const FILTERS: [Filter; 4] = [Filter::Branch, Filter::User, Filter::Date, Filter::Paths];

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
        Filter::Branch => values.extend(git.log_choices().into_iter().map(branch_choice)),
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
        if !self.surface.workspace() {
            return;
        }
        if self.log_ui.is_none() {
            let value = self.git.log_filter.clone().unwrap_or_default();
            let text = cx.new(|cx| InputState::new(window, cx).placeholder(tr("preview.input")).default_value(value));
            let branches = cx.new(|cx| InputState::new(window, cx).placeholder(tr("branch.search")));
            let jump = cx.new(|cx| InputState::new(window, cx).placeholder(tr("log.jump")));
            let submitted = cx.subscribe_in(&jump, window, |this, state, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    let name = state.read(cx).value().trim().to_owned();
                    if !name.is_empty() {
                        this.submit_log_jump(name, window, cx);
                    }
                }
            });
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
                compact_filters: false,
                text,
                branches,
                jump,
                jump_open: false,
                jump_status: None,
                jump_task: None,
                _subscriptions: vec![changed, searched, submitted],
                branch_search: String::new(),
                closed_groups: HashSet::new(),
                tree: true,
                files_open: true,
                extents: Default::default(),
                containing: Vec::new(),
                selected: None,
                containing_task: None,
            });
        }
        let ui = self.log_ui.as_mut().unwrap();
        let root = self.git.selected_root().map_or(&self.git.repo_path, |r| &r.repo);
        let oid = self.git.detail.as_ref().map(|d| (root.clone(), d.summary.oid.clone()));
        if ui.selected != oid {
            ui.selected = oid.clone();
            self.detail_selected = None;
            self.diff_scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
            self.detail_expanded.clear();
            ui.containing.clear();
            ui.containing_task = None;
            ui.files_open = true;
            if let (Some(session), Some(oid)) = (self.git.selected.and_then(|i| self.git.log_session(i)), oid) {
                ui.containing_task = Some(cx.spawn(async move |owner, cx| {
                    cx.background_executor().timer(std::time::Duration::from_millis(180)).await;
                    let target = oid.1.clone();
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

    pub(super) fn cancel_log_jump(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(ui) = self.log_ui.as_mut() else { return false };
        let visible = ui.jump_open || ui.jump_status.is_some();
        ui.jump_open = false;
        ui.jump_status = None;
        ui.jump_task = None;
        if visible {
            cx.notify();
        }
        visible
    }

    pub(super) fn open_log_jump(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_log_jump(cx);
        self.log_speed_search.clear();
        if let Some(ui) = &mut self.log_ui {
            ui.jump_open = true;
            ui.jump.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            });
            cx.notify();
        }
    }

    fn submit_log_jump(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        self.log_focused = true;
        self.seek_log(LogTarget::Commit(name), cx);
    }

    pub(super) fn seek_log(&mut self, target: LogTarget, cx: &mut Context<Self>) {
        if let Some(history) = &self.git.multi {
            let index = self.git.commits.iter().enumerate().find_map(|(i, row)| {
                let matches = match &target {
                    LogTarget::ChildOf(id) => self.git.same_log_root(i) && row.parents.contains(id),
                    LogTarget::Commit(id) => {
                        row.oid.starts_with(id)
                            || history
                                .view
                                .at(i)
                                .is_some_and(|r| r.refs.iter().any(|v| v.oid == row.oid && (&v.name == id || &v.refname == id)))
                    }
                };
                matches.then_some(i)
            });
            if let Some(ui) = &mut self.log_ui {
                ui.jump_open = false;
                ui.jump_status = index.is_none().then(|| tr("log.missing"));
            }
            if let Some(index) = index {
                self.select_commit(index, cx);
            }
            cx.notify();
            return;
        }
        let Some(session) = self.git.session.clone() else { return };
        let Some(ui) = &mut self.log_ui else { return };
        let revision = self.git.log_revision;
        let selected = self.git.selected;
        let query = self.git.log_query();
        let total = self.git.log_total;
        let loaded = self.git.log_start..self.git.log_start + self.git.commits.len();
        ui.jump_open = false;
        ui.jump_status = Some(tr("log.finding"));
        ui.jump_task = Some(cx.spawn(async move |owner, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let Some((index, oid)) = session.log_position(&query, target)? else {
                        return Ok(None);
                    };
                    if index >= total {
                        return Ok(None);
                    }
                    let page = if loaded.contains(&index) {
                        None
                    } else {
                        let start = page_start_for(index, COMMIT_LOG_PAGE);
                        Some((start, log_viewport::load_page(&session, &query, start)?))
                    };
                    Ok::<_, rebased_core::RepoError>(Some((index, oid, page)))
                })
                .await;
            let _ = owner.update(cx, |this, cx| {
                let Some(ui) = &mut this.log_ui else { return };
                ui.jump_status = None;
                cx.notify();
                if this.git.log_revision != revision || this.git.selected != selected {
                    return;
                }
                match result {
                    Ok(Some((index, oid, page))) => {
                        let (start, rows) = match &page {
                            Some((start, (rows, _))) => (*start, rows),
                            None => (this.git.log_start, &this.git.commits),
                        };
                        if rows.get(index - start).is_none_or(|row| row.oid != oid) {
                            ui.jump_status = Some(tr("log.missing"));
                            return;
                        }
                        if let Some((start, (rows, graph))) = page {
                            this.git.commits = rows;
                            this.git.graph_rows = graph;
                            this.git.log_start = start;
                            this.git.log_revision += 1;
                            this.git.preserve_log_view = false;
                        }
                        this.select_commit(index, cx);
                    }
                    Ok(None) => ui.jump_status = Some(tr("log.missing")),
                    Err(error) => this.git.error = Some(error.to_string()),
                }
            });
        }));
        cx.notify();
    }

    pub(super) fn refresh_log_action(&mut self, cx: &mut Context<Self>) {
        self.cancel_log_jump(cx);
        self.git.load_branches();
        self.git.refresh();
        cx.notify();
    }

    pub(super) fn focus_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_log_jump(cx);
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
            [&ui.text, &ui.branches, &ui.jump]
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
        let active = title.is_some() || (filter == Filter::Paths && self.git.multi.is_some());
        let text = title.unwrap_or_else(|| filter.title().into());
        shell::trigger(filter.title(), filter.title())
            .px(px(3.0))
            .h(px(ui::log_row()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_size(px(ui::body()))
                    .text_color(rgb(if active { ui::fg() } else { ui::muted() }))
                    .child(div().max_w(px(100.0)).truncate().child(text))
                    .child(ui::tinted_icon("icons/chevronDown.svg", 12.0, ui::palette().icon)),
            )
            .dropdown_menu(move |menu, _, cx| Self::filter_items(menu, &owner, filter, cx))
            .into_any_element()
    }

    fn filter_items(menu: PopupMenu, owner: &WeakEntity<Self>, filter: Filter, cx: &App) -> PopupMenu {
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
            if filter == Filter::Paths {
                menu = root.read(cx).root_menu(menu, owner);
            }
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
    }

    fn clear_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.git.leave_combined_log();
        self.git.clear_log_filter();
        if let Some(ui) = &self.log_ui {
            ui.text.update(cx, |s, cx| s.set_value("", window, cx));
        }
        cx.notify();
    }

    fn compact_filter_menu(&self, clear: bool, cx: &Context<Self>) -> AnyElement {
        let owner = cx.weak_entity();
        let regex = self.git.log_regex;
        let case = self.git.log_match_case;
        shell::trigger("log-filters", tr("log.filters"))
            .size(px(26.))
            .px_0()
            .child(ui::tinted_icon(
                "icons/filter.svg",
                16.,
                if clear { ui::accent() } else { ui::palette().icon },
            ))
            .dropdown_menu(move |mut menu, window, cx| {
                for filter in FILTERS {
                    let root = owner.clone();
                    menu = menu.submenu(filter.title(), window, cx, move |menu, _, cx| {
                        Self::filter_items(menu, &root, filter, cx)
                    });
                }
                let reset = owner.clone();
                menu = menu.separator();
                for (key, on) in [("regex", regex), ("case", case)] {
                    let root = owner.clone();
                    menu = menu.item(Item::new(tr(key)).checked(on).on_click(move |_, _, cx| {
                        let _ = root.update(cx, |this, cx| {
                            this.toggle_match_mode(key, cx);
                        });
                    }));
                }
                menu.separator()
                    .item(Item::new(tr("clear.filters")).disabled(!clear).on_click(move |_, window, cx| {
                        let _ = reset.update(cx, |this, cx| this.clear_filters(window, cx));
                    }))
            })
            .into_any_element()
    }

    fn toggle_match_mode(&mut self, key: &str, cx: &mut Context<Self>) {
        if key == "regex" {
            self.git.log_regex = !self.git.log_regex;
        } else {
            self.git.log_match_case = !self.git.log_match_case;
        }
        self.git.reload_log_query();
        cx.notify();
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
                        this.toggle_match_mode("regex", cx);
                    })),
            )
            .child(
                ui::chip("Cc", self.git.log_match_case)
                    .px(px(3.0))
                    .tooltip(|w, cx| Tooltip::new(tr("case")).build(w, cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_match_mode("case", cx);
                    })),
            );
        let owner = cx.weak_entity();
        let refs = self.settings.preferences.log_refs;
        let branches = self.log_branches_visible();
        let details = self.settings.preferences.log_details;
        let clear = self.git.multi.is_some()
            || !self.git.log_branch_filters.is_empty()
            || !self.git.log_author_filters.is_empty()
            || !self.git.log_paths_filter.is_empty()
            || self.git.log_filter.is_some()
            || self.git.log_since_days.is_some();
        let preview = self.settings.preferences.log_preview;
        let right = self.settings.preferences.log_preview_right;
        let view_options = shell::trigger("log-view", tr("view.options"))
            .px_1()
            .child(ui::icon("icons/show.svg"))
            .dropdown_menu_with_anchor(gpui::Anchor::TopRight, move |menu, _, _| {
                let labels = owner.clone();
                let tree = owner.clone();
                let show = owner.clone();
                let toggle = owner.clone();
                let settings = owner.clone();
                let mut menu = menu
                    .item(Item::new(tr("show.refs")).checked(refs).on_click(move |_, _, cx| {
                        let _ = labels.update(cx, |this, cx| {
                            this.change_log_options(|s| s.preferences.log_refs = !s.preferences.log_refs, cx);
                        });
                    }))
                    .item(Item::new(tr("show.branches")).checked(branches).on_click(move |_, _, cx| {
                        let _ = tree.update(cx, |this, cx| this.switch_branches(cx));
                    }))
                    .item(Item::new(tr("show.details")).checked(details).on_click(move |_, _, cx| {
                        let _ = show.update(cx, |this, cx| {
                            this.change_log_options(|s| s.preferences.log_details = !s.preferences.log_details, cx);
                        });
                    }))
                    .separator()
                    .item(Item::new(preferences::tr("logPreview")).checked(preview).on_click(move |_, _, cx| {
                        let _ = toggle.update(cx, |this, cx| {
                            this.change_log_options(|s| s.preferences.log_preview = !s.preferences.log_preview, cx);
                        });
                    }));
                for (side, key) in [(false, "previewBottom"), (true, "previewRight")] {
                    let dock = owner.clone();
                    menu = menu.item(
                        Item::new(preferences::tr(key))
                            .checked(preview && right == side)
                            .on_click(move |_, _, cx| {
                                let _ = dock.update(cx, |this, cx| {
                                    this.change_log_options(
                                        |s| {
                                            s.preferences.log_preview = true;
                                            s.preferences.log_preview_right = side;
                                        },
                                        cx,
                                    );
                                });
                            }),
                    );
                }
                menu.separator().item(Item::new(tr("settings")).on_click(move |_, _, cx| {
                    let _ = settings.update(cx, |this, cx| this.open_settings("log", cx));
                }))
            });
        let compact = ui.compact_filters;
        let field = div()
            .w(px(217.0))
            .min_w(px(if compact { 36. } else { 92. }))
            .max_w(gpui::relative(0.4))
            .child(ui::field(
                Input::new(&ui.text)
                    .prefix(ui::icon("icons/search.svg"))
                    .when(!compact, |field| field.suffix(suffix))
                    .cleanable(true),
                m::CONTROL,
            ));
        let mut bar = div()
            .flex()
            .items_center()
            .w_full()
            .h(px(m::ACTION_BAR))
            .flex_none()
            .min_w_0()
            .pl(px(3.0))
            .pr(px(6.0))
            .gap(px(5.0))
            .overflow_hidden()
            .child(field);
        if compact {
            bar = bar.child(self.compact_filter_menu(clear, cx));
        } else {
            for filter in FILTERS {
                bar = bar.child(self.log_filter_menu(filter, cx));
            }
        }
        bar.when(clear && !compact, |el| {
            el.child(
                ui::action("log-clear", "icons/close.svg", tr("clear.filters"), false).on_click(cx.listener(|this, _, window, cx| {
                    this.clear_filters(window, cx);
                })),
            )
        })
        .child(div().flex_1())
        .when(self.git.multi.as_ref().is_some_and(multi::History::busy), |bar| {
            bar.child(
                ui::action("log-cancel", "icons/close.svg", tr("cancel"), false).on_click(cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus_handle, cx);
                    this.stop_combined_read(cx);
                })),
            )
        })
        .when(!self.git.multi.as_ref().is_some_and(multi::History::busy), |bar| {
            bar.child(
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
                        let binding = self.settings.preferences.keymap.shortcut("menu.reload").unwrap_or_default();
                        format!("{}  {binding}  {first}–{last} / {}", tr("refresh"), self.git.log_total)
                    },
                    false,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.refresh_log_action(cx);
                })),
            )
        })
        .child(view_options)
        .child(
            ui::action("log-search", "icons/search.svg", tr("log.search"), false)
                .on_click(cx.listener(|this, _, window, cx| this.open_log_jump(window, cx))),
        )
        .into_any_element()
    }

    fn log_branches_visible(&self) -> bool {
        if self.log_layout == LogLayout::ToolWindow {
            self.settings.preferences.log_tool_branches
        } else {
            self.settings.preferences.log_branches
        }
    }

    fn switch_branches(&mut self, cx: &mut Context<Self>) {
        self.change_log_options(
            |s| {
                let visible = if s.log_in_editor {
                    &mut s.preferences.log_branches
                } else {
                    &mut s.preferences.log_tool_branches
                };
                *visible = !*visible;
            },
            cx,
        );
    }

    fn branch_rail(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .h_full()
            .flex_none()
            .w(px(37.0))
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
        if !self.log_branches_visible() {
            return self.branch_rail(cx);
        }
        let mut body = div().id("log-branches-tree").flex_1().min_h_0().overflow_y_scroll().px_1();
        let needle = &ui.branch_search;
        let owner = cx.weak_entity();
        let current = self.git.branches.iter().find(|b| b.current && self.git.multi.is_none());
        if let Some(branch) = current.filter(|b| b.name.to_lowercase().contains(needle)) {
            let name = branch.name.clone();
            body = body.child(
                ui::interactive("log-head")
                    .w_full()
                    .justify_start()
                    .h(px(ui::tree_row()))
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
                .log_choices()
                .into_iter()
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
                    .h(px(ui::tree_row()))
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
                let local = kind == ReferenceKind::Local && self.git.multi.is_none();
                let is_current = local && current.is_some_and(|b| b.refname == reference.refname);
                let change = owner.clone();
                let toggle = choice.clone();
                let row = ui::interactive(reference.refname.clone())
                    .h(px(ui::tree_row()))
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
            .w(px(self.pane_sizes.branches))
            .max_w(gpui::relative(0.29))
            .h_full()
            .flex_initial()
            .min_w_0()
            .overflow_hidden()
            .border_r_1()
            .border_color(rgb(ui::border()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(m::ACTION_BAR))
                    .px_1()
                    .child(div().flex_1().min_w_0().child(ui::field(
                        Input::new(&ui.branches).prefix(ui::icon("icons/search.svg")).cleanable(true),
                        m::FIELD,
                    )))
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
        let compact = ui.compact_filters;
        let owner = cx.weak_entity();
        let threshold = 500. + (ui::body() - 12.).max(0.) * 16.;
        let rows = div()
            .on_children_prepainted(move |children, window, _| {
                let Some(toolbar) = children.first() else { return };
                let narrow = f32::from(toolbar.size.width) < threshold;
                if narrow != compact {
                    let owner = owner.clone();
                    window.on_next_frame(move |_, cx| {
                        let _ = owner.update(cx, |root, cx| {
                            if let Some(ui) = &mut root.log_ui {
                                ui.compact_filters = narrow;
                                cx.notify();
                            }
                        });
                    });
                }
            })
            .flex()
            .flex_col()
            .relative()
            .flex_1()
            .min_w(gpui::relative(0.38))
            .min_h_0()
            .h_full()
            .child(self.log_toolbar(ui, cx))
            .when_some(self.git.multi.as_ref().and_then(|h| h.problem.clone()), |el, text| {
                el.child(div().px_2().py_1().text_color(rgb(ui::palette().error)).child(text))
            })
            .child(table.clone())
            .when(ui.jump_open || ui.jump_status.is_some(), |el| {
                let mut popup = div()
                    .absolute()
                    .top(px(38.))
                    .right(px(10.))
                    .w(px(338.))
                    .max_w_full()
                    .rounded(px(m::RADIUS))
                    .border_1()
                    .border_color(rgb(ui::accent()))
                    .bg(rgb(ui::panel()))
                    .p_2()
                    .shadow_md()
                    .occlude();
                if ui.jump_open {
                    popup = popup.child(Input::new(&ui.jump).prefix(ui::icon("icons/search.svg")));
                } else if let Some(status) = ui.jump_status {
                    popup = popup.child(status).on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.cancel_log_jump(cx);
                        }),
                    );
                }
                el.child(popup)
            })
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
        let extents = ui.extents.clone();
        let branches = self.log_branches_visible();
        let details = self.settings.preferences.log_details;
        let log = div()
            .on_children_prepainted(move |bounds, _, _| {
                if branches {
                    if let Some(branch) = bounds.first() {
                        extents.branches.set(branch.size.width.into());
                    }
                }
                if details {
                    if let Some(detail) = bounds.last() {
                        extents.details.set(detail.size.width.into());
                    }
                }
            })
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .bg(rgb(ui::panel()))
            .child(self.branch_column(ui, cx))
            .when(branches, |panel| {
                panel.child(self.pane_split("split-branches", ui::SplitHandle::Branches, cx))
            })
            .child(rows)
            .when(details, |pane| {
                pane.child(self.pane_split("split-log-detail", ui::SplitHandle::Details, cx))
                    .child(self.log_details(ui, cx))
            });
        let o = &self.settings.preferences;
        if !o.log_preview || self.panel_visible(WorkspacePanelKind::Diff, cx) {
            return log.size_full().into_any_element();
        }
        let right = o.log_preview_right;
        let pane = if right {
            ui::SplitHandle::PreviewRight
        } else {
            ui::SplitHandle::PreviewBottom
        };
        let preview = div()
            .flex_none()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .when(right, |el| {
                el.w(px(self.pane_sizes.preview_width)).max_w(gpui::relative(0.55)).h_full()
            })
            .when(!right, |el| {
                el.h(px(self.pane_sizes.preview_height)).max_h(gpui::relative(0.65)).w_full()
            });
        let preview = if self.git.selected_commits.len() == 1 {
            preview.child(self.commit_diff_panel(cx))
        } else {
            preview
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(ui::bg()))
                .text_color(rgb(ui::muted()))
                .child(ui::message("log.select.one"))
        };
        let extents = ui.extents.clone();
        div()
            .on_children_prepainted(move |bounds, _, _| {
                if let Some(preview) = bounds.last() {
                    let extent = if right { preview.size.width } else { preview.size.height };
                    extents.preview.set(extent.into());
                }
            })
            .flex()
            .when(!right, |el| el.flex_col())
            .size_full()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .child(log)
            .child(self.pane_split("log-preview-split", pane, cx))
            .child(preview)
            .into_any_element()
    }
}
