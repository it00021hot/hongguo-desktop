use std::collections::HashSet;

use hongguo_api::{calendar::CalendarItem, client::ApiEnv, reservation};
use hongguo_common::{AppError, AppResult};

use super::{Removal, RemovalMode, model::Entry};

pub(super) async fn remove(
    entries: Vec<Entry>,
    mode: RemovalMode,
    env: &ApiEnv,
) -> AppResult<Removal> {
    let mut removal = Removal {
        removed: Vec::new(),
        errors: Vec::new(),
    };
    if entries.is_empty() {
        return Ok(removal);
    }

    let candidates = match mode {
        RemovalMode::Row => {
            let [entry] = entries.as_slice() else {
                return Err(AppError::InvalidArgs("单条取消只能选择一个预约".into()));
            };
            let error = reservation::reserve_series(&entry.series_id, false, env)
                .await
                .err();
            vec![(entry, error)]
        }
        RemovalMode::Selection { online } => {
            let mut ids = HashSet::new();
            let mut selected = Vec::new();
            for entry in &entries {
                if let Some(id) = record_id(entry) {
                    ids.insert(id.to_owned());
                    selected.push(entry);
                } else {
                    removal.errors.push(AppError::ReservationVerification(
                        "missing reservation record ID".into(),
                    ));
                }
            }
            if selected.is_empty() {
                return Ok(removal);
            }
            let mut ids = ids.into_iter().collect::<Vec<_>>();
            ids.sort();
            let error = reservation::delete_selected(&ids, online, env).await.err();
            selected
                .into_iter()
                .map(|entry| (entry, error.clone()))
                .collect()
        }
    };

    // A booked show can change tabs while the request is in flight. Read both
    // membership lists from a new session so moving tabs cannot count as deletion.
    let (offline, online) = tokio::try_join!(
        reservation::fetch_reservations_for_verification(false, env),
        reservation::fetch_reservations_for_verification(true, env),
    )
    .map_err(|error| AppError::ReservationVerification(error.to_string()))?;
    reconcile(candidates, offline.iter().chain(&online), &mut removal);
    Ok(removal)
}

fn reconcile<'a>(
    candidates: Vec<(&Entry, Option<AppError>)>,
    current: impl Iterator<Item = &'a CalendarItem> + Clone,
    removal: &mut Removal,
) {
    let series = current
        .clone()
        .map(|item| item.series_id.as_str())
        .collect::<HashSet<_>>();
    let records = current
        .filter_map(|item| item.reservation_item_id.as_deref())
        .collect::<HashSet<_>>();
    for (entry, error) in candidates {
        if series.contains(entry.series_id.as_str())
            || record_id(entry).is_some_and(|id| records.contains(id))
        {
            removal
                .errors
                .push(error.unwrap_or(AppError::ReservationStillListed));
        } else {
            removal.removed.push(entry.key.clone());
        }
    }
}

fn record_id(entry: &Entry) -> Option<&str> {
    entry.reservation.as_ref()?.reservation_item_id.as_deref()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reservation(series: &str, record: &str, online: bool) -> CalendarItem {
        CalendarItem {
            series_id: series.into(),
            reservation_item_id: Some(record.into()),
            is_online: online,
            ..Default::default()
        }
    }

    fn entry(series: &str, record: &str, online: bool) -> Entry {
        Entry {
            key: record.into(),
            series_id: series.into(),
            reservation: Some(reservation(series, record, online)),
            ..Default::default()
        }
    }

    fn outcome() -> Removal {
        Removal {
            removed: Vec::new(),
            errors: Vec::new(),
        }
    }

    #[test]
    fn verifies_two_selected_entries_from_each_tab() {
        let selected = [
            entry("show-1", "record-1", false),
            entry("show-2", "record-2", false),
            entry("show-3", "record-3", true),
            entry("show-4", "record-4", true),
        ];
        let unselected_offline = [reservation("kept-1", "keep-1", false)];
        let unselected_online = [reservation("kept-2", "keep-2", true)];
        let mut removal = outcome();
        reconcile(
            selected.iter().map(|entry| (entry, None)).collect(),
            unselected_offline.iter().chain(&unselected_online),
            &mut removal,
        );
        assert_eq!(
            removal.removed,
            ["record-1", "record-2", "record-3", "record-4"]
        );
        assert!(removal.errors.is_empty());
    }

    #[test]
    fn tab_migration_is_not_removal_but_verified_absence_wins_over_write_error() {
        let moved = entry("show-1", "record-1", false);
        let removed = entry("show-2", "record-2", false);
        let online = [reservation("show-1", "new-record-1", true)];
        let mut removal = outcome();
        reconcile(
            vec![
                (&moved, None),
                (&removed, Some(AppError::Network("response lost".into()))),
            ],
            online.iter(),
            &mut removal,
        );
        assert_eq!(removal.removed, ["record-2"]);
        assert!(matches!(
            removal.errors.as_slice(),
            [AppError::ReservationStillListed]
        ));
    }
}
