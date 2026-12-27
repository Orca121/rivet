use super::*;
use gpui::{component::scroll::Scrollbar, AnyElement};
use rebased_core::{multi_repo::CombinedLog, CancelToken, CombinedCommit};
use ui::message as tr;

const PAGE: usize = 100;

#[derive(Default)]
pub(super) struct History {
    pub(super) cursor: usize,
    selected: Vec<PathBuf>,
    rows: Vec<CombinedCommit>,
    reader: Option<CombinedLog>,
    loading: Option<CancelToken>,
    problem: Option<String>,
    repos: UniformListScrollHandle,
    commits: UniformListScrollHandle,
    wheel: wheel::Wheel,
}

impl Drop for History {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl History {
    pub(super) fn select(&mut self, index: usize) {
        self.cursor = index;
        self.repos.scroll_to_item(index, ScrollStrategy::Center);
    }

    pub(super) fn cancel(&mut self) {
        if let Some(token) = self.loading.take() {
            token.cancel();
        }
    }

    fn clear(&mut self) {
        self.cancel();
        self.problem = None;
        self.reader = None;
        self.rows.clear();
        self.commits = UniformListScrollHandle::new();
        self.wheel = wheel::Wheel::default();
    }

    pub(super) fn sync(&mut self, recent: &[PathBuf]) {
        self.cursor = self.cursor.min(recent.len().saturating_sub(1));
        let previous = self.selected.len();
        self.selected.retain(|path| recent.contains(path));
        if self.selected.len() != previous {
            self.clear();
        }
    }

    pub(super) fn toggle(&mut self, recent: &[PathBuf]) {
        let Some(path) = recent.get(self.cursor) else { return };
        self.clear();
        if let Some(i) = self.selected.iter().position(|p| p == path) {
            self.selected.remove(i);
        } else {
            self.selected.push(path.clone());
        }
    }

    fn label(&self, repo: &Path) -> String {
        unique_name(repo, &self.selected).display().to_string()
    }
}

fn unique_name<'a>(repo: &'a Path, paths: &[PathBuf]) -> &'a Path {
    for parent in repo.ancestors().skip(1) {
        if let Ok(suffix) = repo.strip_prefix(parent) {
            if !paths.iter().any(|path| path != repo && path.ends_with(suffix)) {
                return suffix;
            }
        }
    }
    repo
}

fn row(repo: String, hash: String, subject: String, author: String, date: String) -> gpui::Div {
    let cell = |text: String| div().min_w_0().truncate().child(text);
    div()
        .flex()
        .items_center()
        .w_full()
        .h(px(ui::metrics::LOG_ROW))
        .px_2()
        .gap_2()
        .child(cell(repo).w(gpui::relative(0.17)))
        .child(cell(hash).w(px(78.)).flex_none().font_family(ui::FONT_MONO))
        .child(cell(subject).flex_1())
        .child(cell(author).w(gpui::relative(0.18)))
        .child(cell(date).w(px(138.)).flex_none())
}

impl RootView {
    pub(super) fn load_multi(&mut self, more: bool, cx: &mut Context<Self>) {
        let h = &mut self.multi;
        h.sync(&self.settings.recent);
        if h.loading.is_some() || h.selected.is_empty() {
            return;
        }
        if !more {
            h.clear();
        }
        let roots = h.selected.clone();
        let reader = h.reader.take();
        let token = CancelToken::new();
        h.loading = Some(token.clone());
        h.problem = None;
        cx.spawn(async move |this, cx| {
            let cancel = token.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut reader = match reader {
                        Some(reader) => reader,
                        None => CombinedLog::open(&roots, 50, Some(&cancel))?,
                    };
                    let page = reader.read_page(PAGE, Some(&cancel))?;
                    Ok::<_, String>((reader, page))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if token.is_cancelled() {
                    return;
                }
                let h = &mut this.multi;
                h.loading = None;
                match result {
                    Ok((reader, page)) => {
                        h.rows.extend(page);
                        h.reader = Some(reader);
                    }
                    Err(message) => h.problem = Some(message),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn multi_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let h = &self.multi;
        let mut bar = div()
            .flex()
            .items_center()
            .h(px(ui::metrics::HEADER))
            .flex_none()
            .gap_2()
            .px_2()
            .child(div().font_weight(gpui::FontWeight::BOLD).child(tr("multi.title")))
            .child(div().text_color(rgb(ui::secondary())).child(format!(
                "{}  {}    ·    {}  {}",
                tr("repositories"),
                h.selected.len(),
                tr("multi.commits"),
                h.rows.len()
            )))
            .child(div().flex_1());
        if h.loading.is_some() {
            bar = bar
                .child(tr("multi.loading"))
                .child(
                    ui::button("multi-cancel", tr("cancel"), false).on_click(cx.listener(|this, _, window, cx| {
                        window.focus(&this.focus_handle, cx);
                        this.multi.cancel();
                        cx.notify();
                    })),
                );
        } else {
            if h.reader.as_ref().is_some_and(CombinedLog::has_more) {
                bar = bar.child(
                    ui::button("multi-more", tr("multi.more"), false).on_click(cx.listener(|this, _, window, cx| {
                        window.focus(&this.focus_handle, cx);
                        this.load_multi(true, cx);
                    })),
                );
            }
            let label = tr(if h.rows.is_empty() && h.reader.is_none() {
                "multi.open"
            } else {
                "refresh"
            });
            bar = if h.selected.is_empty() {
                bar.child(ui::disabled_button(label))
            } else {
                bar.child(ui::button("multi-load", label, true).on_click(cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus_handle, cx);
                    this.load_multi(false, cx);
                })))
            };
        }
        let repos = uniform_list(
            "multi-repos",
            self.settings.recent.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|index| {
                        let path = &this.settings.recent[index];
                        let name = unique_name(path, &this.settings.recent);
                        let parent = path.ancestors().nth(name.components().count());
                        let active = this.multi.cursor == index;
                        div()
                            .id(("multi-repo", index))
                            .flex()
                            .items_center()
                            .h(px(ui::metrics::LOG_ROW))
                            .gap_2()
                            .px_2()
                            .rounded(px(4.))
                            .cursor_pointer()
                            .when(active, |el| el.bg(rgb(ui::selection())))
                            .when(!active, |el| el.hover(|s| s.bg(rgb(ui::hover()))))
                            .child(ui::checkbox(this.multi.selected.contains(path)))
                            .child(
                                div()
                                    .max_w(gpui::relative(0.68))
                                    .truncate()
                                    .flex_none()
                                    .child(name.display().to_string()),
                            )
                            .when_some(parent, |el, p| {
                                el.child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_color(rgb(ui::secondary()))
                                        .child(p.display().to_string()),
                                )
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                window.focus(&this.focus_handle, cx);
                                this.multi.cursor = index;
                                this.multi.toggle(&this.settings.recent);
                                cx.notify();
                            }))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&h.repos)
        .h_full();
        let logs = uniform_list(
            "multi-log",
            h.rows.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, _| {
                range
                    .map(|index| {
                        let h = &this.multi;
                        let c = &h.rows[index];
                        row(
                            h.label(&c.repo),
                            c.short_oid.clone(),
                            c.subject.clone(),
                            c.author.clone(),
                            c.local_time.clone(),
                        )
                        .hover(|s| s.bg(rgb(ui::hover())))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&h.commits)
        .h_full();
        let mut left = div()
            .flex()
            .flex_col()
            .w(gpui::relative(0.28))
            .max_w(px(420.))
            .min_w_0()
            .flex_none()
            .border_r_1()
            .border_color(rgb(ui::border()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(ui::metrics::LOG_ROW))
                    .px_2()
                    .text_color(rgb(ui::secondary()))
                    .child(tr("repositories")),
            );
        if self.settings.recent.is_empty() {
            left = left.child(div().p_2().text_color(rgb(ui::muted())).child(tr("multi.empty")));
        } else {
            left = left.child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(repos)
                    .child(Scrollbar::vertical(&h.repos).viewport_from_layout()),
            );
        }
        let mut right = div().flex().flex_col().flex_1().min_w_0().child(
            row(
                tr("multi.repository").into(),
                tr("multi.hash").into(),
                tr("multi.subject").into(),
                tr("multi.author").into(),
                tr("multi.date").into(),
            )
            .text_color(rgb(ui::secondary()))
            .flex_none(),
        );
        if let Some(error) = &h.problem {
            right = right.child(div().p_2().text_color(rgb(ui::palette().error)).child(error.clone()));
        }
        if !h.rows.is_empty() {
            right = right.child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(logs)
                    .child(h.wheel.list(&h.commits))
                    .child(Scrollbar::vertical(&h.commits).viewport_from_layout()),
            );
        } else if h.loading.is_none() && h.problem.is_none() {
            right = right.child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .text_color(rgb(ui::secondary()))
                    .child(tr(if h.reader.is_some() { "multi.none" } else { "multi.hint" })),
            );
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(bar)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_color(rgb(ui::border()))
                    .child(left)
                    .child(right),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5_selection_changes_cancel_old_reads_and_clear_rows() {
        let roots = ["a/same", "b/same", "third", "fourth"].map(PathBuf::from);
        let mut h = History::default();
        for i in 0..4 {
            h.cursor = i;
            h.toggle(&roots);
        }
        assert_eq!(h.selected, roots);
        assert_eq!(unique_name(&roots[0], &roots), Path::new("a/same"));
        let nested = ["work/a/shared/same", "work/b/shared/same"].map(PathBuf::from);
        assert_eq!(unique_name(&nested[1], &nested), Path::new("b/shared/same"));
        let token = CancelToken::new();
        h.loading = Some(token.clone());
        h.rows.push(CombinedCommit {
            repo: roots[0].clone(),
            oid: "a".repeat(40),
            short_oid: "a".repeat(7),
            subject: "stale".into(),
            author: "Fixture".into(),
            seconds: 0,
            local_time: "1970/01/01 00:00".into(),
        });
        h.problem = Some("stale".into());
        h.toggle(&roots);
        assert!(token.is_cancelled());
        assert!(h.rows.is_empty());
        assert!(h.problem.is_none());
        assert_eq!(h.selected.len(), 3);
        h.sync(&roots[1..2]);
        assert_eq!(h.label(&roots[1]), "same");
        assert_eq!(h.cursor, 0);
        assert_eq!(h.selected, roots[1..2]);
    }
}
