use super::{
    Kind, feed,
    model::{Entry, Page, Query},
};
use crate::{bridge, events::SessionHandle, i18n::tr};
use hongguo_service::library_service::{self, Removal, RemovalMode};
use nsh_core::prelude::*;
use std::collections::HashSet;

#[derive(Clone, Copy)]
pub(super) struct Batch {
    pub(super) busy: Signal<bool>,
    pub(super) managing: Signal<bool>,
    pub(super) selected: Signal<HashSet<String>>,
    pub(super) feedback: Signal<SharedString>,
    query: Signal<Query>,
    result: feed::Feed,
    context: feed::Context,
}

impl Batch {
    pub(super) fn new(query: Signal<Query>, result: feed::Feed, context: feed::Context) -> Self {
        Self {
            busy: signal(false),
            managing: signal(false),
            selected: signal(HashSet::new()),
            feedback: signal(SharedString::default()),
            query,
            result,
            context,
        }
    }

    pub(super) fn reconcile_selection(self) {
        effect(move || {
            self.result.with(|page| {
                if !self.selected.with_untracked(HashSet::is_empty) {
                    self.selected.update(|selected| {
                        selected
                            .retain(|key| page.is_some_and(|page| page.items.contains_key(key)));
                    });
                }
            });
        });
    }

    pub(super) fn remove(self, session: SessionHandle, kind: Kind, entries: Vec<Entry>) {
        if self.busy.get_untracked() || self.result.loading() || entries.is_empty() {
            return;
        }
        self.busy.set(true);
        self.feedback.set(SharedString::default());
        let identity = session.identity();
        let state = session.with(|session| session.state.clone());
        let mode = if self.managing.get_untracked() {
            RemovalMode::Selection {
                online: self.query.with(|query| query.online),
            }
        } else {
            RemovalMode::Row
        };
        let requested = entries.len();
        spawn(async move {
            let outcome =
                bridge::request(library_service::remove(state, kind.into(), entries, mode)).await;
            if session.identity() == identity {
                match outcome {
                    Ok(outcome) => self.apply_removal(session, kind, identity, requested, outcome),
                    Err(error) => self.feedback.set(error.text()),
                }
            }
            self.busy.set(false);
        });
    }

    fn apply_removal(
        self,
        session: SessionHandle,
        kind: Kind,
        identity: u64,
        requested: usize,
        outcome: Removal,
    ) {
        let page_offsets_changed =
            matches!(kind, Kind::Reservations | Kind::Liked) && !outcome.removed.is_empty();
        if !outcome.removed.is_empty() {
            let removed: HashSet<&str> = outcome.removed.iter().map(String::as_str).collect();
            if let Some(page) = self.result.get() {
                self.result.mutate(remaining_page(page, &removed));
            }
            self.selected
                .update(|keys| retain_unconfirmed(keys, &removed));
        }
        if outcome.errors.is_empty() {
            self.managing.set(false);
            self.feedback.set(
                tr("batch.done")
                    .replace("{count}", &outcome.removed.len().to_string())
                    .into(),
            );
        } else {
            self.show_partial_failure(outcome, requested);
        }
        if page_offsets_changed {
            let online = self.query.with(|query| query.online);
            self.query.set(Query {
                identity: Some(identity),
                online,
                ..Default::default()
            });
            session.notify_library();
        }
    }

    fn show_partial_failure(self, outcome: Removal, requested: usize) {
        let mut messages = Vec::new();
        let confirmed = outcome.removed.len();
        let mut failures = 0;
        let mut unconfirmed = 0;
        for error in outcome.errors {
            if matches!(error, hongguo_common::AppError::CollectionVerification(_)) {
                unconfirmed += 1;
            } else {
                failures += 1;
            }
            let message = bridge::Failure::from(error).text();
            if !messages.contains(&message) {
                messages.push(message);
            }
        }
        let details = messages.join("; ");
        if unconfirmed != 0 {
            self.feedback.set(
                tr("batch.unconfirmed")
                    .replace("{confirmed}", &confirmed.to_string())
                    .replace("{requested}", &requested.to_string())
                    .replace("{unconfirmed}", &unconfirmed.to_string())
                    .replace("{failed}", &failures.to_string())
                    .replace("{error}", &details)
                    .into(),
            );
            return;
        }
        self.feedback.set(
            tr("batch.partialFail")
                .replace("{error}", &format!("{failures}/{requested}: {details}"))
                .into(),
        );
    }

    pub(super) fn reset(self) {
        let current = self
            .query
            .get_untracked()
            .for_identity(self.context.identity.get_untracked());
        self.query.set(Query {
            identity: current.identity,
            folder_id: current.folder_id,
            online: current.online,
            ..Default::default()
        });
        self.selected.update(HashSet::clear);
        self.result.refetch();
    }
}

fn remaining_page(mut page: Page, removed: &HashSet<&str>) -> Page {
    page.items
        .retain(|item| !removed.contains(item.key.as_str()));
    page
}

fn retain_unconfirmed(selected: &mut HashSet<String>, removed: &HashSet<&str>) {
    selected.retain(|key| !removed.contains(key.as_str()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_batch_keeps_failed_selections_and_other_rows_across_chunks() {
        let page = Page {
            items: (0..5_000)
                .map(|index| Entry {
                    key: format!("entry-{index}"),
                    ..Default::default()
                })
                .collect(),
            cursor: "next-page".into(),
            has_more: true,
            ..Default::default()
        };
        let mut selected = ["entry-127", "entry-128", "entry-4999"]
            .map(str::to_owned)
            .into();
        let confirmed = HashSet::from(["entry-127", "entry-4999", "not-on-this-page"]);

        let page = remaining_page(page, &confirmed);
        retain_unconfirmed(&mut selected, &confirmed);

        assert_eq!(selected, HashSet::from(["entry-128".to_owned()]));
        assert_eq!(page.items.len(), 4_998);
        assert_eq!(
            page.items.get(127).map(|entry| entry.key.as_str()),
            Some("entry-128")
        );
        assert!(!page.items.contains_key("entry-4999"));
        assert_eq!(page.cursor, "next-page");
        assert!(page.has_more);
    }
}
