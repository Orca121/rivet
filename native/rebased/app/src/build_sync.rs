//! Refresh the file tree and search index after changes to build scripts.
use super::*;
use rebased_core::project::{BuildScripts, ScriptStamp};
use rebased_core::settings::BuildSync;
use std::time::Duration;

#[derive(Default)]
pub(super) struct Monitor {
    watch: Option<gpui::Task<()>>,
    epoch: u64,
    pub snapshot: Option<BuildScripts>,
    pub error: Option<String>,
    pub changed: Option<Vec<&'static str>>,
}

impl Monitor {
    fn poll(&mut self, snapshot: BuildScripts) -> Vec<&'static str> {
        let changes = self.snapshot.as_ref().map(|before| before.changes(&snapshot)).unwrap_or_default();
        self.snapshot = Some(snapshot);
        changes
    }
}

impl RootView {
    pub(super) fn build_policy(&self, settings: &Settings) -> BuildSync {
        self.settings_project()
            .and_then(|path| settings.preferences.build_sync.get(&path).copied())
            .unwrap_or_default()
    }

    pub(super) fn watch_build_files(&mut self, manual: bool, cx: &mut Context<Self>) {
        self.build_monitor = Monitor::default();
        let Some(repo) = self.settings_project() else { return };
        let policy = self.build_policy(&self.settings);
        self.build_monitor.watch = Some(cx.spawn(async move |owner, cx| {
            let mut manual = manual;
            loop {
                let Ok(epoch) = owner.update(cx, |this, _| this.build_monitor.epoch) else {
                    return;
                };
                let project = repo.clone();
                let files = cx.background_executor().spawn(async move { BuildScripts::read(&project) }).await;
                let accepted = owner.update(cx, |this, cx| {
                    if this.build_monitor.epoch != epoch || this.saving_build_script() {
                        return false;
                    }
                    let monitor = &mut this.build_monitor;
                    match files {
                        Ok(snapshot) => {
                            let notify = monitor.error.take().is_some() || monitor.snapshot.is_none();
                            let changes = monitor.poll(snapshot);
                            if manual || (policy.enabled && !changes.is_empty()) {
                                this.refresh_file_status(cx);
                                this.sync_build_files(changes, cx);
                            } else if notify && this.preferences.is_some() {
                                cx.notify();
                            }
                        }
                        Err(e) => {
                            let error = e.to_string();
                            if monitor.error.as_ref() != Some(&error) {
                                monitor.error = Some(error);
                                if this.preferences.is_some() {
                                    cx.notify();
                                }
                            }
                        }
                    }
                    true
                });
                match accepted {
                    Err(_) => return,
                    Ok(true) if !policy.enabled => return,
                    Ok(true) => manual = false,
                    Ok(false) => {}
                }
                cx.background_executor().timer(Duration::from_secs(2)).await;
            }
        }));
    }

    pub(super) fn refresh_file_status(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.git.session.clone() else { return };
        let revision = self.git.status_revision;
        self.status_read = Some(cx.spawn(async move |owner, cx| {
            let (status, operation) = cx
                .background_executor()
                .spawn(async move { (session.status(), rebased_core::write_ops::PendingOperation::read(session.path())) })
                .await;
            let _ = owner.update(cx, |this, cx| {
                if this.git.status_revision != revision {
                    return;
                }
                let changed = this.git.sync_operation(operation);
                match status {
                    Ok(entries) if entries != this.git.status => this.git.install_status(entries),
                    Ok(_) if !changed => return,
                    Ok(_) => {}
                    Err(error) => this.git.error = Some(format!("{} · {error}", preferences::tr("refreshStatusError"))),
                }
                cx.notify();
            });
        }));
    }

    fn refresh_index_after_write(&mut self, cx: &mut Context<Self>) {
        if self.indexing.is_some() {
            self.index_again = true;
        } else {
            self.start_indexing(true, cx);
        }
    }

    pub(super) fn update_project_files(&mut self, cx: &mut Context<Self>) {
        self.refresh_project(cx);
        if self.finder.visible() {
            self.refresh_search(cx);
        }
        self.refresh_index_after_write(cx);
    }

    fn sync_build_files(&mut self, changes: Vec<&'static str>, cx: &mut Context<Self>) {
        self.build_monitor.changed = Some(changes);
        self.update_project_files(cx);
        cx.notify();
    }

    pub(super) fn after_project_save(&mut self, script: Option<(&'static str, Option<ScriptStamp>)>, cx: &mut Context<Self>) {
        if let Some((name, stamp)) = script {
            let monitor = &mut self.build_monitor;
            monitor.epoch = monitor.epoch.wrapping_add(1);
            if let Some(snapshot) = &mut monitor.snapshot {
                snapshot.record(name, stamp);
            }
            let policy = self.build_policy(&self.settings);
            if policy.enabled && policy.any {
                self.sync_build_files(vec![name], cx);
                return;
            }
        }
        self.refresh_index_after_write(cx);
    }
}
