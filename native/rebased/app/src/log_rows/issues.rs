//! Issue references in commit subjects. Hover reads only the current repository view.
use super::*;
use std::ops::Range;

pub(super) struct Preview {
    row: usize,
    offset: usize,
    token: String,
    point: gpui::Point<gpui::Pixels>,
    ready: bool,
    _timer: gpui::Task<()>,
}

fn references(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut offset = 0;
    text.split_inclusive(|c: char| !(c.is_alphanumeric() || "_-#!/".contains(c)))
        .filter_map(move |part| {
            let start = offset;
            offset += part.len();
            let word = part.trim_end_matches(|c: char| !c.is_alphanumeric());
            let number = if let Some(value) = word.strip_prefix(['#', '!']) {
                value
            } else {
                let (project, number) = word.split_once('-')?;
                if !(2..=32).contains(&project.len())
                    || !project.as_bytes()[0].is_ascii_uppercase()
                    || !project.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
                {
                    return None;
                }
                number
            };
            if number.is_empty() || number.len() > 12 || !number.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            Some(start..start + word.len())
        })
}

impl LogTable {
    pub(super) fn subject(&self, commit: &CommitSummary, global: usize, cx: &Context<Self>) -> AnyElement {
        let text = &commit.subject;
        let mut matches = references(text).take(12).peekable();
        let base = div().id(("subject", global)).flex_1().min_w_0();
        let Some(delay) = self.display.hover_ms.filter(|_| matches.peek().is_some()) else {
            let tip = text.clone();
            return base
                .truncate()
                .child(text.clone())
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                .into_any_element();
        };
        let mut content = base.flex().items_center().whitespace_nowrap().overflow_hidden();
        let plain = |start: usize, s: &str| {
            let tip = text.clone();
            div()
                .id(("subject-part", start))
                .flex_none()
                .child(s.to_owned())
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        };
        let mut from = 0;
        for span in matches {
            let offset = span.start;
            if from < offset {
                content = content.child(plain(from, &text[from..offset]));
            }
            from = span.end;
            let token = text[span].to_owned();
            content = content.child(
                div()
                    .id(("issue-ref", offset))
                    .flex_none()
                    .text_color(rgb(ui::link()))
                    .child(div().hover(|el| el.underline()).child(token.clone()))
                    .children(self.issue_preview(global, offset, cx))
                    .on_hover(cx.listener(move |this, inside: &bool, window, cx| {
                        if !inside {
                            if this.hover.as_ref().is_some_and(|h| (h.row, h.offset) == (global, offset)) {
                                this.hover = None;
                                cx.notify();
                            }
                            return;
                        }
                        let point = window.mouse_position();
                        let timer = cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(std::time::Duration::from_millis(delay.into())).await;
                            let _ = this.update(cx, |table, cx| {
                                if let Some(h) = table.hover.as_mut().filter(|h| (h.row, h.offset) == (global, offset)) {
                                    h.ready = true;
                                    cx.notify();
                                }
                            });
                        });
                        this.hover = Some(Preview {
                            row: global,
                            offset,
                            token: token.clone(),
                            point,
                            ready: false,
                            _timer: timer,
                        });
                        cx.notify();
                    })),
            );
        }
        if from < text.len() {
            content = content.child(plain(from, &text[from..]));
        }
        content.into_any_element()
    }

    fn issue_preview(&self, row: usize, offset: usize, cx: &App) -> Option<AnyElement> {
        let hover = self.hover.as_ref().filter(|h| h.ready && (h.row, h.offset) == (row, offset))?;
        let owner = self.root.upgrade()?;
        let root = owner.read(cx);
        let current = self.commits.get(row.checked_sub(self.log_start)?)?;
        if root.preferences.is_some() || !current.subject.get(offset..)?.starts_with(&hover.token) {
            return None;
        }
        let token = &hover.token;
        let git = &root.git;
        let review = if let Some(num) = token.strip_prefix('#') {
            git.github_prs
                .iter()
                .find(|pr| pr.number == num)
                .map(|pr| (tr("issue.pr"), &pr.title, &pr.author, &pr.state))
        } else if let Some(num) = token.strip_prefix('!') {
            git.gitlab_mrs
                .iter()
                .find(|mr| mr.iid == num)
                .map(|mr| (tr("issue.mr"), &mr.title, &mr.author, &mr.state))
        } else {
            None
        };
        let mut card = div()
            .flex()
            .flex_col()
            .gap_1()
            .w(px(342.))
            .p_3()
            .rounded(px(6.))
            .shadow_md()
            .border_1()
            .border_color(rgb(ui::border()))
            .bg(rgb(ui::panel()))
            .text_color(rgb(ui::palette().fg))
            .text_size(px(ui::body()))
            .child(div().text_color(rgb(ui::link())).child(token.clone()));
        if let Some((kind, title, author, state)) = review {
            card = card.child(div().truncate().child(title.clone())).child(
                div()
                    .text_color(rgb(ui::muted()))
                    .truncate()
                    .child(format!("{kind} · {author} · {state}")),
            );
        }
        card = card.child(div().text_color(rgb(ui::muted())).child(tr("issue.local")));
        let related = self.commits.iter().filter(|row| {
            row.oid != current.oid && row.subject.contains(token.as_str()) && references(&row.subject).any(|r| &row.subject[r] == token)
        });
        for row in std::iter::once(current).chain(related).take(4) {
            let time = if self.display.commit_time {
                &row.commit_local_time
            } else {
                &row.local_time
            };
            card = card.child(div().truncate().child(row.subject.clone())).child(
                div()
                    .truncate()
                    .text_size(px(ui::small()))
                    .text_color(rgb(ui::secondary()))
                    .child(format!("{}  ·  {}  ·  {}", row.short_oid, row.author_name, time)),
            );
        }
        Some(
            gpui::deferred(
                gpui::anchored()
                    .position(hover.point)
                    .offset(point(px(6.), px(22.)))
                    .snap_to_window()
                    .child(card),
            )
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m5_local_issue_links_respect_utf8_and_project_scope() {
        let text = "修复 (#42), ABC-521: !7 and owner/other#42. Skip v1-3, #123x and #42.";
        let ids: Vec<_> = references(text).map(|r| &text[r]).collect();
        assert_eq!(ids, ["#42", "ABC-521", "!7", "#42"]);
    }
}
