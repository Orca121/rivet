//! Keep each text control bound to the pending settings until Apply.
use super::*;
use rebased_core::settings::Preferences;

struct Field {
    page: &'static str,
    key: &'static str,
    value: fn(&Preferences) -> &String,
    store: fn(&mut Preferences, String),
}

macro_rules! field {
    ($page:literal, $key:literal, $member:ident) => {
        Field {
            page: $page,
            key: $key,
            value: |p| &p.$member,
            store: |p, value| p.$member = value,
        }
    };
}

const FIELDS: &[Field] = &[
    field!("fileTypes", "ignoredNames", ignored_names),
    field!("scopes", "searchScope", search_scope),
    field!("templates", "templateFiles", template_files),
    field!("templates", "templateBody", template_body),
];

impl Dialog {
    pub(super) fn invalid_field(&self) -> Option<&'static str> {
        FIELDS.iter().find_map(|field| {
            let value = (field.value)(&self.draft.preferences);
            (value.len() > 1024 || value.chars().any(char::is_control)).then_some(field.key)
        })
    }

    pub(super) fn sync_fields(&mut self, window: &mut Window, cx: &mut Context<RootView>) {
        for field in FIELDS.iter().filter(|field| field.page == self.page) {
            if self.fields.contains_key(field.key) {
                continue;
            }
            let value = (field.value)(&self.draft.preferences).clone();
            let state = cx.new(|cx| InputState::new(window, cx).default_value(value));
            let sub = cx.subscribe(&state, move |root, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    if let Some(dialog) = &mut root.preferences {
                        (field.store)(&mut dialog.draft.preferences, input.read(cx).value().to_string());
                        root.settings_note = dialog.invalid_field().map(|key| format!("{} {}", tr(key), tr("invalidField")));
                        cx.notify();
                    }
                }
            });
            self.fields.insert(field.key, Search { state, _sub: sub });
        }
    }

    pub(super) fn field(&self, key: &'static str) -> Div {
        column()
            .gap(px(5.))
            .child(label(key))
            .when_some(self.fields.get(key), |col, field| {
                col.child(
                    Input::new(&field.state)
                        .aria_label(tr(key))
                        .bg(rgb(ui::palette().bg))
                        .h(px(28.))
                        .text_size(px(ui::body())),
                )
            })
    }
}
