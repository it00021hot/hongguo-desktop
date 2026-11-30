use crate::bootstrap::Session;
use nsh_core::file_dialog::FileFilter;
use std::{
    cmp::Ordering,
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

pub(in crate::features) const EXTENSIONS: [&str; 3] = ["mp4", "mov", "m4v"];

#[derive(Clone, PartialEq, Eq)]
pub(in crate::features) struct Playlist {
    paths: Arc<[PathBuf]>,
    pub(in crate::features) initial: u32,
}

impl Playlist {
    pub(in crate::features) fn from_selection(path: PathBuf) -> Self {
        let mut paths: Vec<_> = path.parent().map_or_else(Vec::new, directory_videos);
        if !paths.contains(&path) {
            paths.push(path.clone());
        }
        let mut names: Vec<_> = paths
            .into_iter()
            .map(|path| (file_name(&path).to_lowercase(), path))
            .collect();
        names.sort_unstable_by(|(left, a), (right, b)| {
            natural_cmp(left, right).then_with(|| a.cmp(b))
        });
        let paths: Vec<_> = names.into_iter().map(|(_, path)| path).collect();
        let initial = paths
            .iter()
            .position(|entry| entry == &path)
            .and_then(|index| u32::try_from(index).ok())
            .unwrap_or_default();
        Self {
            paths: paths.into(),
            initial,
        }
    }

    pub(super) fn path(&self, index: u32) -> Option<&Path> {
        self.paths.get(index as usize).map(PathBuf::as_path)
    }

    pub(super) fn adjacent(&self, index: u32, delta: i32) -> Option<u32> {
        let target = index.checked_add_signed(delta)?;
        self.path(target)?;
        Some(target)
    }
}

fn natural_cmp(left: &str, right: &str) -> Ordering {
    let mut a = left.as_bytes();
    let mut b = right.as_bytes();
    while let (Some(&x), Some(&y)) = (a.first(), b.first()) {
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let end_a = a
                .iter()
                .position(|byte| !byte.is_ascii_digit())
                .unwrap_or(a.len());
            let end_b = b
                .iter()
                .position(|byte| !byte.is_ascii_digit())
                .unwrap_or(b.len());
            let (digits_a, rest_a) = a.split_at(end_a);
            let (digits_b, rest_b) = b.split_at(end_b);
            let significant_a = significant_digits(digits_a);
            let significant_b = significant_digits(digits_b);
            let order = significant_a
                .len()
                .cmp(&significant_b.len())
                .then_with(|| significant_a.cmp(significant_b))
                .then_with(|| end_a.cmp(&end_b));
            if order != Ordering::Equal {
                return order;
            }
            a = rest_a;
            b = rest_b;
        } else {
            let order = x.cmp(&y);
            if order != Ordering::Equal {
                return order;
            }
            a = &a[1..];
            b = &b[1..];
        }
    }
    a.len().cmp(&b.len())
}

fn significant_digits(digits: &[u8]) -> &[u8] {
    &digits[digits
        .iter()
        .position(|&byte| byte != b'0')
        .unwrap_or(digits.len())..]
}

pub(super) fn native_path(path: &Path) -> Option<String> {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        // NSH can open normal local/UNC paths. Keep the range source for device paths.
        if path.is_absolute()
            && matches!(path.components().next(), Some(Component::Prefix(prefix))
                if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::UNC(_, _)))
        {
            return path.to_str().map(ToOwned::to_owned);
        }
    }
    let _ = path;
    None
}

fn directory_videos(parent: &Path) -> Vec<PathBuf> {
    let entries = match parent.read_dir() {
        Ok(entries) => entries,
        Err(error) => {
            log::warn!("[Local video] stage=list detail={error}");
            return Vec::new();
        }
    };
    let filter = FileFilter::new("", EXTENSIONS);
    entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .filter(|path| filter.matches(path))
        .collect()
}

pub(super) fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

pub(in crate::features) fn tracked_episode(
    session: &Session,
    path: &Path,
) -> Option<(String, u32)> {
    session.state.queue().completed_episode_for_path(path)
}

#[derive(Clone)]
pub(super) struct FileInfo {
    pub index: u32,
    pub title: String,
    pub started: Instant,
    pub native_path: Option<String>,
}
