use crate::{
    AppState, AppStateInner, device, download_service::queue::DownloadQueue, settings_service,
};
use hongguo_common::{AppResult, model::Settings};
use hongguo_store::paths;
use std::{path::Path, sync::Arc};

pub use hongguo_store::paths::data_dir;

pub enum DataRoot<'a> {
    Desktop,
    Mobile(&'a Path),
}

pub fn open(data_root: DataRoot<'_>) -> AppResult<AppState> {
    let started_at = std::time::Instant::now();
    if let DataRoot::Mobile(root) = data_root {
        paths::set_absolute_data_root(root);
    }

    let store = device::open_application_store(&paths::db_file())?;
    let settings = match store.settings()? {
        Some(settings) => settings_service::normalize(settings)?,
        None => default_settings(data_root),
    };
    let tasks = store.tasks()?;
    let (device, _) = device::adopt_sync(&store);
    settings_service::apply_cache_root(&settings);
    let queue = DownloadQueue::restore(tasks, settings.max_concurrency);
    Ok(Arc::new(AppStateInner::new(
        store, device, settings, queue, started_at,
    )))
}

fn default_settings(data_root: DataRoot<'_>) -> Settings {
    match data_root {
        DataRoot::Desktop => Settings::default(),
        DataRoot::Mobile(_) => Settings {
            download_dir: data_dir().join("downloads").to_string_lossy().into_owned(),
            ..Settings::default()
        },
    }
}
