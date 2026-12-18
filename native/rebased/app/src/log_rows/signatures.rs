//! Load signature verdicts for visible rows only.
use super::*;
use rebased_core::repo::CommitSignature;

#[derive(Default)]
pub(super) struct Cache {
    values: BTreeMap<String, Option<CommitSignature>>,
    task: Option<gpui::Task<()>>,
    viewport: std::ops::Range<usize>,
}

impl LogTable {
    pub(super) fn request_signatures(&mut self, range: std::ops::Range<usize>, cx: &mut Context<Self>) {
        self.signatures.viewport = range.clone();
        if !self.display.signature || self.signatures.task.is_some() {
            return;
        }
        let Some(session) = self.session.clone() else { return };
        let needs_load = range
            .filter_map(|i| self.commits.get(i.checked_sub(self.log_start)?))
            .any(|row| !self.signatures.values.contains_key(&row.oid));
        if !needs_load {
            return;
        }
        self.signatures.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(120)).await;
            let Ok(ids) = this.update(cx, |table, _| {
                table
                    .signatures
                    .viewport
                    .clone()
                    .filter_map(|i| table.commits.get(i.checked_sub(table.log_start)?))
                    .filter(|row| !table.signatures.values.contains_key(&row.oid))
                    .take(64)
                    .map(|row| row.oid.clone())
                    .collect::<Vec<_>>()
            }) else {
                return;
            };
            let entries = cx
                .background_executor()
                .spawn(async move {
                    let statuses = session.commit_signatures(&ids).ok();
                    ids.into_iter()
                        .enumerate()
                        .map(move |(i, id)| (id, statuses.as_ref().and_then(|v| v.get(i)).cloned()))
                })
                .await;
            let _ = this.update(cx, |table, cx| {
                let cache = &mut table.signatures;
                if cache.values.len() >= 1024 {
                    cache.values.retain(|id, _| table.commits.iter().any(|row| &row.oid == id));
                }
                let count = cache.values.len();
                cache.values.extend(entries);
                cache.task = None;
                if count != cache.values.len() {
                    cx.notify();
                }
            });
        }));
    }
}

impl Cache {
    pub(super) fn cell(&self, oid: &str, row: usize) -> AnyElement {
        use CommitSignature::*;
        let cell = div().id(("log-signature", row)).w(px(24.)).flex_none().flex().justify_center();
        let Some(value) = self.values.get(oid) else {
            return cell.into_any_element();
        };
        let Some(value) = value else {
            return cell
                .child("?")
                .text_color(rgb(ui::muted()))
                .tooltip(|window, cx| Tooltip::new(tr("signature.unavailable")).build(window, cx))
                .into_any_element();
        };
        let label = match value {
            Unsigned => return cell.into_any_element(),
            Verified { signer, fingerprint } => format!("{}\n{}\n{}", tr("signature.good"), signer, fingerprint),
            UnknownTrust => tr("signature.trust").to_owned(),
            Expired => tr("signature.expired").to_owned(),
            ExpiredKey => tr("signature.expired.key").to_owned(),
            RevokedKey => tr("signature.revoked").to_owned(),
            Bad => tr("signature.bad").to_owned(),
            Unavailable => tr("signature.unavailable").to_owned(),
        };
        let path = match (matches!(value, Verified { .. }), ui::is_dark()) {
            (true, true) => "icons/verified_dark.svg",
            (true, false) => "icons/verified.svg",
            (false, true) => "icons/signed_dark.svg",
            (false, false) => "icons/signed.svg",
        };
        cell.child(gpui::img(path).size(px(16.)))
            .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
            .into_any_element()
    }
}
