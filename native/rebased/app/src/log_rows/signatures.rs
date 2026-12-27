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
    pub(super) fn signature_key(&self, index: usize) -> String {
        let id = &self.commits[index].oid;
        match &self.roots {
            Some(roots) => format!("{}/{id}", roots.indices[self.log_start + index]),
            None => id.clone(),
        }
    }

    pub(super) fn request_signatures(&mut self, range: std::ops::Range<usize>, cx: &mut Context<Self>) {
        self.signatures.viewport = range.clone();
        if !self.display.signature || self.signatures.task.is_some() {
            return;
        }
        let Some(session) = self.session.clone() else { return };
        let needs_load = range
            .filter_map(|i| i.checked_sub(self.log_start))
            .any(|i| i < self.commits.len() && !self.signatures.values.contains_key(&self.signature_key(i)));
        if !needs_load {
            return;
        }
        self.signatures.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(120)).await;
            let Ok((roots, ids)) = this.update(cx, |table, _| {
                let mut groups = BTreeMap::<usize, Vec<(String, String)>>::new();
                for index in table
                    .signatures
                    .viewport
                    .clone()
                    .filter_map(|i| i.checked_sub(table.log_start))
                    .filter(|&i| i < table.commits.len() && !table.signatures.values.contains_key(&table.signature_key(i)))
                    .take(64)
                {
                    let slot = table.roots.as_ref().map_or(0, |r| r.indices[table.log_start + index]);
                    groups
                        .entry(slot)
                        .or_default()
                        .push((table.signature_key(index), table.commits[index].oid.clone()));
                }
                (table.roots.as_ref().map(|r| r.roots.clone()), groups)
            }) else {
                return;
            };
            let entries = cx
                .background_executor()
                .spawn(async move {
                    let mut entries = Vec::new();
                    for (slot, batch) in ids {
                        let source = roots.as_ref().map_or(&session, |r| &r[slot].session);
                        let (keys, ids): (Vec<_>, Vec<_>) = batch.into_iter().unzip();
                        let statuses = source.commit_signatures(&ids).ok();
                        entries.extend(
                            keys.into_iter()
                                .enumerate()
                                .map(|(i, id)| (id, statuses.as_ref().and_then(|v| v.get(i)).cloned())),
                        );
                    }
                    entries
                })
                .await;
            let _ = this.update(cx, |table, cx| {
                let cache = &mut table.signatures;
                if cache.values.len() >= 1024 {
                    cache.values.clear();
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
                .tooltip(|window, cx| ui::row_tooltip(tr("signature.unavailable"), window, cx))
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
            .tooltip(move |window, cx| ui::row_tooltip(label.clone(), window, cx))
            .into_any_element()
    }
}
