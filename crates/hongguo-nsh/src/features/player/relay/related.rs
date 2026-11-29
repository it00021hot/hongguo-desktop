use crate::{bridge, events::SessionHandle};
use hongguo_common::model::Series;
use hongguo_service::contracts::detail::RelatedSeries;
use nsh_core::prelude::*;

#[derive(Clone, PartialEq)]
pub(crate) struct Snapshot {
    pub id: String,
    pub identity: u64,
    pub current: Option<Series>,
    pub related: RelatedSeries,
}

pub(crate) type Related = Resource<Snapshot, bridge::Failure>;

pub(super) fn observe(
    session: SessionHandle,
    selection: Signal<(String, u32)>,
    active: Memo<bool>,
) -> Related {
    resource(
        move || {
            active
                .get()
                .then(|| (selection.get().0, session.identity()))
        },
        move |(id, identity), _| {
            let state = session.with(|session| session.state.clone());
            bridge::request(async move {
                let related = hongguo_service::catalog_service::related(&id, &state).await?;
                let current =
                    hongguo_service::series_service::registry::cached(&state, &id).await?;
                Ok(Snapshot {
                    id,
                    identity,
                    current,
                    related,
                })
            })
        },
    )
}
