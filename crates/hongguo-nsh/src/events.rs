use crate::bootstrap::Session;
use hongguo_service::events::ServiceEvent;
use hongguo_service::login_service::events::LoginMfaStateEvent;
use nsh_core::prelude::*;
use std::sync::Arc;
use tokio::sync::broadcast::error::RecvError;

#[derive(Clone, Copy)]
pub(crate) struct SessionHandle {
    session: Stored<Arc<Session>>,
    identity: Signal<u64>,
    account_identity: Signal<u64>,
    settings_revision: Signal<u64>,
    account_profile: Signal<u64>,
    downloads: Signal<u64>,
    merges: Signal<u64>,
    library: Signal<u64>,
    follow_notices: Signal<u64>,
    notice_preferences: crate::features::library::NoticePreferences,
    notifications: crate::notifications::Notifications,
    login_notice: Signal<SharedString>,
    playback: crate::features::player::PreferenceSignals,
    progress: crate::features::player::ProgressMemory,
    social: crate::features::player::SocialMemory,
    emoji_collections: crate::features::emoji::CollectionMemory,
    danmaku: crate::features::player::DanmakuPreferences,
}

impl SessionHandle {
    pub(crate) fn new(session: Arc<Session>) -> Self {
        let mut events = session.state.events().subscribe();
        session.start_notice_checks();
        let handle = Self {
            session: stored(session),
            identity: signal(0),
            account_identity: signal(0),
            settings_revision: signal(0),
            account_profile: signal(0),
            downloads: signal(0),
            merges: signal(0),
            library: signal(0),
            follow_notices: signal(0),
            notice_preferences: crate::features::library::NoticePreferences::new(),
            notifications: crate::notifications::Notifications::current(),
            login_notice: signal(SharedString::default()),
            playback: crate::features::player::PreferenceSignals::new(),
            progress: crate::features::player::ProgressMemory::new(),
            social: crate::features::player::SocialMemory::new(),
            emoji_collections: crate::features::emoji::CollectionMemory::new(),
            danmaku: crate::features::player::DanmakuPreferences::new(),
        };
        spawn(async move {
            loop {
                match events.recv().await {
                    Ok(ServiceEvent::DeviceRegistered(_)) => {
                        handle.identity.update(|version| *version += 1)
                    }
                    Ok(ServiceEvent::AccountProfileChanged) => {
                        handle.account_profile.update(|version| *version += 1)
                    }
                    Ok(ServiceEvent::LoginMfa(event)) => {
                        handle.login_notice.set(match event {
                            LoginMfaStateEvent::Success { name } => {
                                crate::i18n::tr("settings.loginSuccess")
                                    .replace("{name}", &name)
                                    .into()
                            }
                            LoginMfaStateEvent::Waiting { server_tip } => server_tip.into(),
                            LoginMfaStateEvent::Failed {
                                message_kind,
                                message,
                            } => {
                                let localized = crate::i18n::tr(&message_kind);
                                if localized.as_str() == message_kind && !message.is_empty() {
                                    message.into()
                                } else {
                                    localized
                                }
                            }
                        });
                        handle.notify_identity();
                    }
                    Ok(
                        ServiceEvent::DownloadTaskAdded(_)
                        | ServiceEvent::DownloadProgress(_)
                        | ServiceEvent::DownloadCompleted(_)
                        | ServiceEvent::DownloadFailed(_)
                        | ServiceEvent::DownloadStopped(_)
                        | ServiceEvent::DownloadQueueChanged(_),
                    ) => handle.notify_downloads(),
                    Ok(
                        ServiceEvent::MergeTaskAdded(_)
                        | ServiceEvent::MergeProgress(_)
                        | ServiceEvent::MergeCompleted(_)
                        | ServiceEvent::MergeFailed(_),
                    ) => handle.notify_merges(),
                    Ok(ServiceEvent::FollowNotices(event)) => {
                        handle.notify_follow_notices();
                        if handle.notice_preferences.enabled.get_untracked() {
                            spawn(async move {
                                for notice in event.notices {
                                    if let Err(error) = handle
                                        .notifications
                                        .send(
                                            &format!("follow-{}", notice.id),
                                            &notice.title,
                                            &notice.detail,
                                        )
                                        .await
                                    {
                                        log::warn!(
                                            "[NSH follow notices] system delivery failed: {error}"
                                        );
                                    }
                                }
                            });
                        }
                    }
                    Ok(_) => {}
                    Err(RecvError::Lagged(count)) => {
                        log::warn!(
                            "[NSH events] subscriber lagged by {count}; refreshing snapshots"
                        );
                        handle.notify_identity();
                        handle.account_profile.update(|version| *version += 1);
                        handle.notify_downloads();
                        handle.notify_merges();
                        handle.notify_library();
                        handle.notify_follow_notices();
                    }
                    Err(RecvError::Closed) => break,
                }
            }
        });
        handle
    }

    pub(crate) fn with<R>(self, read: impl FnOnce(&mut Arc<Session>) -> R) -> R {
        self.session.with(read)
    }
    pub(crate) fn identity(self) -> u64 {
        self.identity.get()
    }
    /// 账号身份版本：只在登录、登出或账号切换时递增。播放身份换档沿用
    /// `identity` 刷新设备数据，但不应清空账号相关的首页频道与当前播放位置。
    pub(crate) fn account_identity(self) -> u64 {
        self.account_identity.get()
    }
    pub(crate) fn settings_revision(self) -> u64 {
        self.settings_revision.get()
    }
    pub(crate) fn notify_settings(self) {
        self.settings_revision.update(|version| *version += 1);
    }
    pub(crate) fn account_profile(self) -> u64 {
        self.account_profile.get()
    }
    pub(crate) fn playback_preferences(self) -> crate::features::player::PreferenceSignals {
        self.playback
    }
    pub(crate) fn playback_progress(self) -> crate::features::player::ProgressMemory {
        self.progress
    }
    pub(crate) fn social_memory(self) -> crate::features::player::SocialMemory {
        self.social
    }
    pub(crate) fn emoji_collections(self) -> crate::features::emoji::CollectionMemory {
        self.emoji_collections
    }
    pub(crate) fn danmaku_preferences(self) -> crate::features::player::DanmakuPreferences {
        self.danmaku
    }
    pub(crate) fn downloads(self) -> u64 {
        self.downloads.get()
    }
    pub(crate) fn notify_downloads(self) {
        self.downloads.update(|version| *version += 1);
    }
    pub(crate) fn merges(self) -> u64 {
        self.merges.get()
    }
    pub(crate) fn notify_merges(self) {
        self.merges.update(|version| *version += 1);
    }
    pub(crate) fn library(self) -> u64 {
        self.library.get()
    }
    pub(crate) fn follow_notices(self) -> u64 {
        self.follow_notices.get()
    }
    pub(crate) fn notice_preferences(self) -> crate::features::library::NoticePreferences {
        self.notice_preferences
    }
    pub(crate) fn notifications(self) -> crate::notifications::Notifications {
        self.notifications
    }
    pub(crate) fn notify_follow_notices(self) {
        self.follow_notices.update(|version| *version += 1);
        self.notify_library();
    }
    pub(crate) fn notify_identity(self) {
        self.identity.update(|version| *version += 1);
        self.account_identity.update(|version| *version += 1);
    }
    pub(crate) fn notify_library(self) {
        self.library.update(|version| *version += 1);
    }
    pub(crate) fn login_notice(self) -> SharedString {
        self.login_notice.get()
    }
    pub(crate) fn clear_login_notice(self) {
        self.login_notice.set(SharedString::default());
    }
}
