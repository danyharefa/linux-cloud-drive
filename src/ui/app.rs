//! Main application state, Elm update loop, multi-mount lifecycle, and 3-pane composition.

use crate::accounts::{
    default_mount_target, discover_untracked_remotes, load_accounts_sync, load_google_oauth_sync,
    load_settings_sync, next_available_drive_slot, parse_google_oauth_client_json, save_accounts,
    save_google_oauth, save_settings, AppSettings, CloudAccount, CloudProvider, GoogleOAuthConfig,
};
use crate::history::{load_history_sync, save_history, LogEntry};
use crate::platform::{self, DriverStatus, LocalDiskSpace};
use crate::engine::account_ops::{self, OAuthEvent, QuotaInfo};
use crate::engine::browser::{self, LsEntry};
use crate::engine::mount_manager::{self, ActiveMountHandle, MountEvent, MountEventKind};
use crate::engine::rc_client::{self, VfsTelemetry};
use crate::security;
use crate::tray::{self, TrayAction, TrayHandle};
use crate::ui::{
    add_account_modal, browser_view, confirm_modal, dashboard_view, logs_view, settings_view,
    sidebar, theme,
};
use chrono::{DateTime, Local, Utc};
use iced::widget::{button, column, container, mouse_area, row, stack, text, text_input, Space};
use iced::{window, Alignment, Element, Length, Padding, Point, Size, Subscription, Task, Theme};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::watch;
use uuid::Uuid;

pub const MAX_LOG_ENTRIES: usize = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Home,
    Browser,
    Monitor,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFilter {
    Activity,
    ErrorsOnly,
    All,
}

#[derive(Debug, Clone)]
pub struct StatusNotice {
    pub text: String,
    pub is_error: bool,
}

#[derive(Debug, Clone)]
pub enum BrowserLoadState {
    Idle,
    Loading,
    Loaded(Vec<LsEntry>),
    Error(String),
}

#[derive(Debug, Clone)]
pub enum QuotaState {
    Loading,
    Loaded(QuotaInfo),
    AuthRequired,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OAuthAuthMode {
    Browser,
    PasteToken,
}

#[derive(Debug, Clone)]
pub enum AddAccountStage {
    Editing,
    Working {
        status: String,
        auth_url: Option<String>,
    },
    Error(String),
}

#[derive(Debug, Clone)]
pub struct AddAccountModal {
    pub provider: CloudProvider,
    pub display_name: String,
    pub display_name_edited_manually: bool,
    pub remote_name: String,
    pub remote_edited_manually: bool,
    pub mount_target: String,
    pub mount_edited_manually: bool,
    pub endpoint_url: String,
    pub username: String,
    pub secret: String,
    pub s3_provider: String,
    pub s3_region: String,
    pub auto_mount: bool,
    pub is_reconnect: bool,
    pub oauth_mode: OAuthAuthMode,
    pub pasted_token: String,
    pub recent_oauth_logs: Vec<String>,
    pub stage: AddAccountStage,
    pub pending_account: Option<CloudAccount>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileClipboardOp {
    Copy,
    Cut,
}

#[derive(Debug, Clone)]
pub struct FileClipboardItem {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub op: FileClipboardOp,
}

#[derive(Debug, Clone)]
pub struct ContextMenuItem {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
}

#[derive(Debug, Clone)]
pub struct ContextMenuState {
    pub x: f32,
    pub y: f32,
    pub item: Option<ContextMenuItem>,
    pub dest_dir: String,
    pub in_browser: bool,
}

#[derive(Debug, Clone)]
pub struct RenameItemDraft {
    pub path: String,
    pub original_name: String,
    pub is_dir: bool,
    pub draft: String,
    pub in_browser: bool,
}

#[derive(Debug, Clone)]
pub enum ConfirmAction {
    DeleteAccount {
        account_id: Uuid,
        remote_name: String,
    },
    DeleteItem {
        path: String,
        name: String,
        is_dir: bool,
        in_browser: bool,
    },
}

#[derive(Debug, Clone)]
pub struct ConfirmModal {
    pub title: String,
    pub summary: String,
    pub awareness_text: String,
    pub proceed_label: String,
    pub acknowledged: bool,
    pub action: ConfirmAction,
}

pub struct App {
    pub main_window: Option<window::Id>,
    pub active_tab: Tab,
    pub _tray: Option<TrayHandle>,
    pub tray_ids: Option<(String, String, String)>,

    // Multi-cloud accounts, mounts, quotas, and settings
    pub accounts: Vec<CloudAccount>,
    pub selected_account_id: Option<Uuid>,
    pub active_mounts: HashMap<Uuid, ActiveMountHandle>,
    pub reconnect_attempts: HashMap<Uuid, u8>,
    pub reconnect_due: HashMap<Uuid, DateTime<Utc>>,
    pub health_restarting: HashSet<Uuid>,
    pub quotas: HashMap<String, QuotaState>,
    pub settings: AppSettings,
    pub google_oauth: GoogleOAuthConfig,
    pub driver_status: DriverStatus,
    pub engine_version: Option<String>,
    pub accounts_save_seq: u64,
    pub accounts_saved_seq: u64,
    pub settings_save_seq: u64,
    pub settings_saved_seq: u64,

    // Dashboard (This PC / File Explorer) state
    pub search_query: String,
    pub search_input_id: text_input::Id,
    pub status_notice: Option<StatusNotice>,
    pub drag_hover_active: bool,
    pub cursor_pos: Point,
    pub window_size: Size,
    pub file_clipboard: Option<FileClipboardItem>,
    pub context_menu: Option<ContextMenuState>,
    pub rename_item_draft: Option<RenameItemDraft>,
    pub dash_inside_drive: bool,
    pub compact_drive_cards: bool,
    pub local_disk_space: Option<LocalDiskSpace>,
    pub prev_pending_uploads: HashMap<Uuid, u64>,
    pub last_backup_at: HashMap<Uuid, String>,
    pub sync_speed_history: VecDeque<u64>,
    pub new_folder_draft: Option<String>,
    pub rename_account_draft: Option<(Uuid, String)>,
    pub dash_current_path: String,
    pub dash_files_state: BrowserLoadState,
    pub dash_selected_file: Option<String>,
    pub dash_request_id: u64,
    pub dash_history: Vec<String>,
    pub dash_history_pos: usize,

    // Add Account wizard modal
    pub add_account_modal: Option<AddAccountModal>,
    pub oauth_cancel_tx: Option<watch::Sender<bool>>,

    // Confirmation dialog state
    pub confirm_modal: Option<ConfirmModal>,

    pub logs: VecDeque<LogEntry>,
    pub next_log_id: u64,
    pub selected_log_ids: HashSet<u64>,
    pub last_selected_log_id: Option<u64>,
    pub log_shift_held: bool,
    pub log_top_count: String,
    pub logs_copy_feedback: Option<String>,
    pub log_filter: LogFilter,

    // Browser tab state
    pub remotes: Vec<(String, String)>,
    pub remotes_loading: bool,
    pub remotes_request_id: u64,
    pub browser_path: String,
    pub browser_loaded_path: String,
    pub browser_target_path: String,
    pub browser_state: BrowserLoadState,
    pub browser_cache: HashMap<String, Vec<LsEntry>>,
    pub browser_selected_path: Option<String>,
    pub browser_expanded_paths: HashSet<String>,
    pub browser_loading_branches: HashSet<String>,
    pub browser_request_id: u64,
    pub show_hidden_files: bool,

    pub history_save_seq: u64,
    pub history_saved_seq: u64,

    // Settings drafts
    pub settings_mount_root_draft: String,
    pub settings_custom_engine_draft: String,
    pub settings_write_back_draft: String,
    pub settings_poll_interval_draft: String,
    pub settings_feedback: Option<String>,
    pub settings_oauth_client_id_draft: String,
    pub settings_oauth_client_secret_draft: String,
    pub settings_oauth_project_id_draft: String,
    pub settings_oauth_feedback: Option<String>,
    pub oauth_save_seq: u64,
    pub oauth_saved_seq: u64,

    pub telemetry_tick_count: u64,
    pub pending_exit: bool,
}

#[derive(Debug, Clone)]
pub enum Message {
    // Window, Tray, & Global Shortcuts
    WindowOpened(window::Id),
    CloseRequested(window::Id),
    WindowFileHovered,
    WindowFileDropped(PathBuf),
    WindowFilesHoveredLeft,
    CursorMoved(Point),
    WindowResized(Size),
    OpenFileContextMenu {
        path: String,
        name: String,
        is_dir: bool,
        dest_dir: String,
        in_browser: bool,
    },
    OpenFolderContextMenu {
        dest_dir: String,
        in_browser: bool,
    },
    CloseContextMenu,
    FileCopy {
        path: String,
        name: String,
        is_dir: bool,
    },
    FileCut {
        path: String,
        name: String,
        is_dir: bool,
    },
    FilePaste {
        dest_dir: String,
        in_browser: bool,
    },
    FilePasteFinished {
        result: Result<String, String>,
        in_browser: bool,
        was_cut: bool,
    },
    StartRenameItem {
        path: String,
        name: String,
        is_dir: bool,
        in_browser: bool,
    },
    RenameItemDraftChanged(String),
    CancelRenameItem,
    SubmitRenameItem,
    FileRenameFinished {
        result: Result<String, String>,
        in_browser: bool,
    },
    RequestDeleteItem {
        path: String,
        name: String,
        is_dir: bool,
        in_browser: bool,
    },
    FileDeleteFinished {
        result: Result<String, String>,
        in_browser: bool,
    },
    CutSelectedShortcut,
    PasteSelectedShortcut,
    RenameSelectedShortcut,
    DeleteSelectedShortcut,
    InstanceWakeup,
    TrayEvent(TrayAction),
    SelectTab(Tab),
    TelemetryTick(DateTime<Utc>),
    FocusSearch,
    SearchQueryChanged(String),
    RefreshShortcut,
    HandleEscape,
    LogModifiersChanged(bool),
    CopySelectedShortcut,
    DismissNotice,
    OpenExternalUrl(String),
    CopyTextToClipboard(String),

    // Accounts & Multi-Mount Dashboard
    VersionLoaded(Result<String, String>),
    RefreshRemotes,
    RemotesLoaded(u64, Result<Vec<(String, String)>, String>),
    DiscoverExistingRemotes,
    ReconnectAccount(Uuid),
    MountAccount(Uuid),
    UnmountAccount(Uuid),
    MountAll,
    UnmountAll,
    OpenAccountFolder(Uuid),
    VfsRefreshed {
        account_id: Uuid,
        result: Result<(), String>,
    },
    MountEvent(MountEvent),
    AutoReconnectTick(Uuid),
    RcStatsLoaded {
        account_id: Uuid,
        result: Result<VfsTelemetry, String>,
    },
    QuotaLoaded {
        remote_name: String,
        result: Result<QuotaInfo, String>,
    },
    ToggleThemeMode,
    ToggleCompactView,
    DashOpenDrive(Uuid),
    DashGoThisPc,
    OpenQuickAccessPath(String),
    StartNewFolder,
    NewFolderNameChanged(String),
    SubmitNewFolder,
    CancelNewFolder,
    NewFolderCreated(Result<String, String>),
    StartRenameAccount(Uuid),
    RenameAccountChanged(String),
    SubmitRenameAccount,
    CancelRenameAccount,
    EnterKeyShortcut,
    DashNavigateTo(String),
    DashNavigateUp,
    DashHistoryBack,
    DashHistoryForward,
    DashSelectFile(String),
    RefreshDashFiles,
    DashFilesLoaded {
        request_id: u64,
        path: String,
        result: Result<Vec<LsEntry>, String>,
    },
    DashUploadFile(Uuid),
    DashUploadPicked(Uuid, Option<String>),
    DashUploadFinished(Result<String, String>),
    DashDownloadFile {
        entry_path: String,
    },
    DashDownloadPicked {
        source: String,
        dest_dir: Option<String>,
    },
    DashDownloadFinished(Result<String, String>),
    RequestDeleteAccount(Uuid),
    AccountDeleted {
        account_id: Uuid,
        remote_name: String,
        result: Result<(), String>,
    },
    AccountsSaved(u64, Result<(), String>),

    // Add Account Wizard
    OpenAddAccountModal,
    CancelAddAccountModal,
    AddModalSelectProvider(CloudProvider),
    AddModalDisplayNameChanged(String),
    AddModalRemoteNameChanged(String),
    AddModalMountTargetChanged(String),
    AddModalPickMountFolder,
    AddModalMountPicked(Option<String>),
    AddModalEndpointChanged(String),
    AddModalUsernameChanged(String),
    AddModalSecretChanged(String),
    AddModalS3ProviderChanged(String),
    AddModalS3RegionChanged(String),
    AddModalToggleAutoMount(bool),
    AddModalAuthModeChanged(OAuthAuthMode),
    AddModalPastedTokenChanged(String),
    SubmitAddAccount,
    SubmitReconnectToken,
    ReconnectTokenApplied {
        account: CloudAccount,
        result: Result<(), String>,
    },
    OAuthProgress(OAuthEvent),
    DirectAccountCreated {
        account: CloudAccount,
        result: Result<(), String>,
    },

    // All Files Browser
    BrowserPathChanged(String),
    NavigateTo(String),
    BrowserSelectPath(String),
    BrowserToggleBranch(String),
    BrowserBranchLoaded {
        request_id: u64,
        path: String,
        result: Result<Vec<LsEntry>, String>,
    },
    NavigateUp,
    RefreshBrowser,
    ToggleShowHiddenFiles,
    BrowserLoaded {
        request_id: u64,
        path: String,
        result: Result<Vec<LsEntry>, String>,
    },
    BrowserUploadHere(String),
    BrowserUploadPicked(String, Option<String>),
    BrowserUploadFinished(Result<String, String>),
    // Confirmation dialog
    ConfirmModalToggleAck(bool),
    ConfirmModalProceed,
    ConfirmModalCancel,

    HistorySaved(u64, Result<(), String>),

    // Logs
    SetLogFilter(LogFilter),
    ToggleLogSelection(u64),
    LogTopCountChanged(String),
    SelectTopLogs,
    ClearLogSelection,
    CopyLogsToClipboard,

    // Settings & Google Cloud OAuth Console
    SettingsMountRootChanged(String),
    SettingsPickMountRoot,
    SettingsMountRootPicked(Option<String>),
    SettingsWriteBackChanged(String),
    SettingsPollIntervalChanged(String),
    SettingsToggleBookmarks(bool),
    SettingsCustomEngineChanged(String),
    SaveSettings,
    SettingsSaved(u64, Result<(), String>),
    OpenGoogleCloudConsole,
    ImportGoogleOAuthJson,
    GoogleOAuthJsonPicked(Option<PathBuf>),
    SettingsOAuthClientIdChanged(String),
    SettingsOAuthClientSecretChanged(String),
    SaveGoogleOAuthSettings,
    ClearGoogleOAuthSettings,
    GoogleOAuthSaved(u64, Result<usize, String>),
    JumpToOAuthSettings,
}

impl App {
    pub fn new() -> (Self, Task<Message>) {
        let tray_setup = tray::init_tray();
        let (tray_handle, tray_ids, tray_warn) = match tray_setup {
            Ok((handle, show_id, mount_id, quit_id)) => {
                (Some(handle), Some((show_id, mount_id, quit_id)), None)
            }
            Err(err) => (None, None, Some(err)),
        };

        let home_dir = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .unwrap_or_else(|_| "/".to_string());
        let settings = load_settings_sync();
        let google_oauth = load_google_oauth_sync();
        let driver_status = platform::check_mount_driver();

        let mut logs = load_history_sync();
        if let Some(warn) = tray_warn {
            logs.push_back(LogEntry::new(
                now_hms(),
                "warn",
                format!("System tray inactive: {warn}"),
                false,
            ));
        }
        let mut next_log_id = 1u64;
        for entry in &mut logs {
            entry.id = next_log_id;
            next_log_id += 1;
        }

        let (accounts, accounts_err) = match load_accounts_sync() {
            Ok(list) => (list, None),
            Err(err) => (Vec::new(), Some(err)),
        };
        let selected_account_id = accounts.first().map(|a| a.id);
        let initial_notice = accounts_err.map(|e| StatusNotice {
            text: e,
            is_error: true,
        });

        let mut app = Self {
            main_window: None,
            active_tab: Tab::Home,
            _tray: tray_handle,
            tray_ids,
            accounts,
            selected_account_id,
            active_mounts: HashMap::new(),
            reconnect_attempts: HashMap::new(),
            reconnect_due: HashMap::new(),
            health_restarting: HashSet::new(),
            quotas: HashMap::new(),
            settings_mount_root_draft: settings.mount_root.clone(),
            settings_custom_engine_draft: settings.custom_engine_path.clone().unwrap_or_default(),
            settings_write_back_draft: settings.vfs_write_back_secs.to_string(),
            settings_poll_interval_draft: settings.poll_interval_secs.to_string(),
            settings_feedback: None,
            settings_oauth_client_id_draft: google_oauth.client_id.clone(),
            settings_oauth_client_secret_draft: google_oauth.client_secret.clone(),
            settings_oauth_project_id_draft: google_oauth.project_id.clone().unwrap_or_default(),
            settings_oauth_feedback: None,
            oauth_save_seq: 0,
            oauth_saved_seq: 0,
            settings,
            google_oauth,
            driver_status,
            engine_version: None,
            accounts_save_seq: 0,
            accounts_saved_seq: 0,
            settings_save_seq: 0,
            settings_saved_seq: 0,
            search_query: String::new(),
            search_input_id: text_input::Id::new("explorer-search-input"),
            status_notice: initial_notice,
            drag_hover_active: false,
            cursor_pos: Point::new(260.0, 180.0),
            window_size: Size::new(1320.0, 820.0),
            file_clipboard: None,
            context_menu: None,
            rename_item_draft: None,
            dash_inside_drive: false,
            compact_drive_cards: false,
            local_disk_space: platform::local_disk_space("/"),
            prev_pending_uploads: HashMap::new(),
            last_backup_at: HashMap::new(),
            sync_speed_history: VecDeque::from(vec![0u64; 10]),
            new_folder_draft: None,
            rename_account_draft: None,
            dash_current_path: String::new(),
            dash_files_state: BrowserLoadState::Idle,
            dash_selected_file: None,
            dash_request_id: 0,
            dash_history: Vec::new(),
            dash_history_pos: 0,
            add_account_modal: None,
            oauth_cancel_tx: None,
            confirm_modal: None,
            logs,
            next_log_id,
            selected_log_ids: HashSet::new(),
            last_selected_log_id: None,
            log_shift_held: false,
            log_top_count: "10".to_string(),
            logs_copy_feedback: None,
            log_filter: LogFilter::Activity,
            remotes: Vec::new(),
            remotes_loading: true,
            remotes_request_id: 1,
            browser_path: home_dir.clone(),
            browser_loaded_path: home_dir.clone(),
            browser_target_path: home_dir.clone(),
            browser_state: BrowserLoadState::Idle,
            browser_cache: HashMap::new(),
            browser_selected_path: None,
            browser_expanded_paths: HashSet::new(),
            browser_loading_branches: HashSet::new(),
            browser_request_id: 1,
            show_hidden_files: false,
            history_save_seq: 0,
            history_saved_seq: 0,
            telemetry_tick_count: 0,
            pending_exit: false,
        };

        let (id, open_task) = window::open(default_window_settings());
        app.main_window = Some(id);

        let mut startup_tasks = vec![
            open_task.map(move |_| Message::WindowOpened(id)),
            app.fetch_version_task(),
            app.refresh_remotes_task(),
            app.fetch_browser_task(home_dir, 1),
        ];

        for acc in &app.accounts {
            let target = acc.mount_target.clone();
            if !platform::is_mount_healthy(&target) {
                startup_tasks.push(
                    Task::perform(
                        async move {
                            platform::sync_file_manager_bookmark(&target, "", false).await;
                        },
                        |()| (),
                    )
                    .discard(),
                );
            }
        }
        let auto_mount_ids: Vec<Uuid> = app
            .accounts
            .iter()
            .filter(|a| a.auto_mount)
            .map(|a| a.id)
            .collect();
        for acc_id in auto_mount_ids {
            startup_tasks.push(app.mount_account_by_id(acc_id));
        }

        let all_remotes: Vec<String> = app
            .accounts
            .iter()
            .map(|a| a.remote_name.clone())
            .collect();
        for rname in all_remotes {
            startup_tasks.push(app.fetch_quota_task(rname));
        }
        if let Some(sel) = app.selected_account_id {
            startup_tasks.push(app.load_dashboard_for_account(sel));
        }

        (app, Task::batch(startup_tasks))
    }

    pub fn title(&self, _window: window::Id) -> String {
        let mounted = self.active_mounts.len();
        if mounted > 0 {
            format!("Linux Cloud Drive ({mounted} mounted)")
        } else {
            "Linux Cloud Drive".to_string()
        }
    }

    pub fn theme(&self, _window: window::Id) -> Theme {
        theme::app_theme(self.settings.dark_mode)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            window::close_requests().map(Message::CloseRequested),
            iced::time::every(Duration::from_secs(5)).map(|_| Message::TelemetryTick(Utc::now())),
            Subscription::run_with_id(
                "single-instance-wakeup",
                platform::single_instance_wakeup_subscription(),
            )
            .map(|_| Message::InstanceWakeup),
        ];

        if let Some((show_id, mount_id, quit_id)) = &self.tray_ids {
            subs.push(
                Subscription::run_with_id(
                    "tray-events",
                    tray::tray_subscription(show_id.clone(), mount_id.clone(), quit_id.clone()),
                )
                .map(Message::TrayEvent),
            );
        }

        subs.push(iced::event::listen_with(|event, status, _id| match event {
            iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(mods)) => {
                Some(Message::LogModifiersChanged(mods.shift()))
            }
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                ..
            }) => Some(Message::HandleEscape),
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::F5),
                ..
            }) => Some(Message::RefreshShortcut),
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowLeft),
                modifiers,
                ..
            }) if modifiers.alt() => Some(Message::DashHistoryBack),
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowRight),
                modifiers,
                ..
            }) if modifiers.alt() => Some(Message::DashHistoryForward),
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowUp),
                modifiers,
                ..
            }) if modifiers.alt() => Some(Message::DashNavigateUp),
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter),
                ..
            }) if status == iced::event::Status::Ignored => Some(Message::EnterKeyShortcut),
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Character(c),
                modifiers,
                ..
            }) if modifiers.command() && c.eq_ignore_ascii_case("f") => Some(Message::FocusSearch),
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Character(c),
                modifiers,
                ..
            }) if modifiers.command() && c.eq_ignore_ascii_case("n") => {
                Some(Message::OpenAddAccountModal)
            }
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Character(c),
                modifiers,
                ..
            }) if modifiers.command() && c.eq_ignore_ascii_case("r") => {
                Some(Message::RefreshShortcut)
            }
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Character(c),
                modifiers,
                ..
            }) if status == iced::event::Status::Ignored
                && modifiers.command()
                && c.eq_ignore_ascii_case("c") =>
            {
                Some(Message::CopySelectedShortcut)
            }
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Character(c),
                modifiers,
                ..
            }) if status == iced::event::Status::Ignored
                && modifiers.command()
                && c.eq_ignore_ascii_case("x") =>
            {
                Some(Message::CutSelectedShortcut)
            }
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Character(c),
                modifiers,
                ..
            }) if status == iced::event::Status::Ignored
                && modifiers.command()
                && c.eq_ignore_ascii_case("v") =>
            {
                Some(Message::PasteSelectedShortcut)
            }
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::F2),
                ..
            }) if status == iced::event::Status::Ignored => Some(Message::RenameSelectedShortcut),
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Delete),
                ..
            }) if status == iced::event::Status::Ignored => Some(Message::DeleteSelectedShortcut),
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                Some(Message::CursorMoved(position))
            }
            iced::Event::Window(iced::window::Event::Resized(size)) => {
                Some(Message::WindowResized(size))
            }
            iced::Event::Window(iced::window::Event::FileHovered(_)) => {
                Some(Message::WindowFileHovered)
            }
            iced::Event::Window(iced::window::Event::FileDropped(path)) => {
                Some(Message::WindowFileDropped(path))
            }
            iced::Event::Window(iced::window::Event::FilesHoveredLeft) => {
                Some(Message::WindowFilesHoveredLeft)
            }
            iced::Event::Window(iced::window::Event::Unfocused) => {
                Some(Message::LogModifiersChanged(false))
            }
            _ => None,
        }));

        Subscription::batch(subs)
    }

    pub fn selected_account(&self) -> Option<&CloudAccount> {
        self.selected_account_id
            .and_then(|id| self.accounts.iter().find(|a| a.id == id))
    }

    /// True only when a drive's mount subprocess has verified FUSE + loopback RC readiness.
    pub fn is_mount_ready(&self, id: Uuid) -> bool {
        self.active_mounts.get(&id).is_some_and(|h| h.ready)
    }

    pub fn protected_delete_roots(&self) -> Vec<String> {
        let mut roots = vec![self.settings.mount_root.clone()];
        for acc in &self.accounts {
            roots.push(acc.mount_target.clone());
        }
        roots
    }

    fn selected_file_entry_for_shortcuts(&self) -> Option<(String, String, bool, bool)> {
        if self.active_tab == Tab::Home && self.dash_inside_drive {
            let sel = self.dash_selected_file.as_ref()?;
            if let BrowserLoadState::Loaded(entries) = &self.dash_files_state {
                if let Some(e) = entries.iter().find(|e| &e.path == sel) {
                    return Some((e.path.clone(), e.name.clone(), e.is_dir, false));
                }
            }
        } else if self.active_tab == Tab::Browser {
            let sel = self.browser_selected_path.as_ref()?;
            let name = sel
                .trim_end_matches(['/', '\\'])
                .rsplit(['/', '\\', ':'])
                .next()
                .unwrap_or(sel)
                .to_string();
            let mut is_dir = false;
            if let BrowserLoadState::Loaded(entries) = &self.browser_state {
                if let Some(e) = entries
                    .iter()
                    .find(|e| browser::join_path(&self.browser_loaded_path, &e.name) == *sel)
                {
                    is_dir = e.is_dir;
                }
            }
            if !is_dir {
                for (parent, entries) in &self.browser_cache {
                    if let Some(e) = entries
                        .iter()
                        .find(|e| browser::join_path(parent, &e.name) == *sel)
                    {
                        is_dir = e.is_dir;
                        break;
                    }
                }
            }
            return Some((sel.clone(), name, is_dir, true));
        }
        None
    }

    fn active_paste_destination(&self) -> Option<(String, bool)> {
        if self.active_tab == Tab::Home && self.dash_inside_drive && !self.dash_current_path.is_empty()
        {
            Some((self.dash_current_path.clone(), false))
        } else if self.active_tab == Tab::Browser && !self.browser_loaded_path.is_empty() {
            Some((self.browser_loaded_path.clone(), true))
        } else {
            None
        }
    }

    /// Resolves the target destination `(dest_path, is_local_mounted, friendly_label)` for drag-and-drop uploads.
    pub fn resolve_drop_upload_target(&self) -> Option<(String, bool, String)> {
        if self.active_tab == Tab::Home && self.dash_inside_drive && !self.dash_current_path.is_empty()
        {
            let acc = self.selected_account()?;
            let is_local = self.is_mount_ready(acc.id) && !browser::is_remote_path(&self.dash_current_path);
            let idx = self
                .accounts
                .iter()
                .position(|a| a.id == acc.id)
                .unwrap_or(0);
            return Some((self.dash_current_path.clone(), is_local, acc.explorer_title(idx)));
        }
        if self.active_tab == Tab::Browser && !self.browser_loaded_path.is_empty() {
            let cur = &self.browser_loaded_path;
            if browser::is_remote_path(cur) {
                return Some((cur.clone(), false, cur.clone()));
            }
            if let Some((idx, acc)) = self.accounts.iter().enumerate().find(|(_, a)| {
                self.is_mount_ready(a.id)
                    && (cur == &a.mount_target
                        || cur.starts_with(&format!("{}/", a.mount_target.trim_end_matches('/'))))
            }) {
                return Some((cur.clone(), true, acc.explorer_title(idx)));
            }
        }
        let target_acc = self
            .selected_account()
            .or_else(|| self.accounts.iter().find(|a| self.is_mount_ready(a.id)))
            .or_else(|| self.accounts.first())?;
        let idx = self
            .accounts
            .iter()
            .position(|a| a.id == target_acc.id)
            .unwrap_or(0);
        if self.is_mount_ready(target_acc.id) {
            Some((
                target_acc.mount_target.clone(),
                true,
                target_acc.explorer_title(idx),
            ))
        } else {
            Some((
                format!("{}:", target_acc.remote_name),
                false,
                target_acc.explorer_title(idx),
            ))
        }
    }

    fn resolve_engine(&self) -> Result<PathBuf, String> {
        account_ops::resolve_engine_binary(self.settings.custom_engine_path.as_deref())
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::WindowOpened(id) => {
                if self.main_window.is_none() {
                    self.main_window = Some(id);
                }
                Task::none()
            }
            Message::CloseRequested(id) => {
                if self.main_window != Some(id) {
                    return Task::none();
                }
                let keep_in_tray = self._tray.is_some() && !self.active_mounts.is_empty();
                if keep_in_tray {
                    self.main_window = None;
                    self.log_shift_held = false;
                    window::close(id)
                } else {
                    self.request_graceful_exit()
                }
            }
            Message::WindowFileHovered => {
                self.drag_hover_active = true;
                Task::none()
            }
            Message::WindowFilesHoveredLeft => {
                self.drag_hover_active = false;
                Task::none()
            }
            Message::WindowFileDropped(path) => {
                self.drag_hover_active = false;
                if self.add_account_modal.is_some() || self.confirm_modal.is_some() {
                    return Task::none();
                }
                let Some((dest_dir, is_local_mount, label)) = self.resolve_drop_upload_target()
                else {
                    self.set_notice("Add a cloud account first before dragging files to upload.", true);
                    return Task::none();
                };
                let bin = match self.resolve_engine() {
                    Ok(b) => b,
                    Err(err) => {
                        self.set_notice(err, true);
                        return Task::none();
                    }
                };
                let item_name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("item")
                    .to_string();
                self.set_notice(format!("Uploading '{item_name}' to {label}..."), false);
                let in_browser = self.active_tab == Tab::Browser;
                Task::perform(
                    account_ops::upload_local_file(bin, path, dest_dir, is_local_mount),
                    move |res| {
                        if in_browser {
                            Message::BrowserUploadFinished(res)
                        } else {
                            Message::DashUploadFinished(res)
                        }
                    },
                )
            }
            Message::CursorMoved(pos) => {
                self.cursor_pos = pos;
                Task::none()
            }
            Message::WindowResized(size) => {
                self.window_size = size;
                self.context_menu = None;
                Task::none()
            }
            Message::OpenFileContextMenu {
                path,
                name,
                is_dir,
                dest_dir,
                in_browser,
            } => {
                if in_browser {
                    self.browser_selected_path = Some(path.clone());
                } else {
                    self.dash_selected_file = Some(path.clone());
                }
                self.context_menu = Some(ContextMenuState {
                    x: self.cursor_pos.x,
                    y: self.cursor_pos.y,
                    item: Some(ContextMenuItem { path, name, is_dir }),
                    dest_dir,
                    in_browser,
                });
                Task::none()
            }
            Message::OpenFolderContextMenu {
                dest_dir,
                in_browser,
            } => {
                if dest_dir.trim().is_empty() {
                    return Task::none();
                }
                self.context_menu = Some(ContextMenuState {
                    x: self.cursor_pos.x,
                    y: self.cursor_pos.y,
                    item: None,
                    dest_dir,
                    in_browser,
                });
                Task::none()
            }
            Message::CloseContextMenu => {
                self.context_menu = None;
                Task::none()
            }
            Message::FileCopy { path, name, is_dir } => {
                self.context_menu = None;
                self.file_clipboard = Some(FileClipboardItem {
                    path,
                    name: name.clone(),
                    is_dir,
                    op: FileClipboardOp::Copy,
                });
                self.set_notice(format!("Copied '{name}'. Right-click or press Ctrl+V to paste."), false);
                Task::none()
            }
            Message::FileCut { path, name, is_dir } => {
                self.context_menu = None;
                self.file_clipboard = Some(FileClipboardItem {
                    path,
                    name: name.clone(),
                    is_dir,
                    op: FileClipboardOp::Cut,
                });
                self.set_notice(format!("Cut '{name}'. Right-click destination or press Ctrl+V to move."), false);
                Task::none()
            }
            Message::FilePaste {
                dest_dir,
                in_browser,
            } => {
                self.context_menu = None;
                let Some(clip) = self.file_clipboard.clone() else {
                    self.set_notice("Clipboard is empty. Copy or Cut a file first.", false);
                    return Task::none();
                };
                let bin = match self.resolve_engine() {
                    Ok(b) => b,
                    Err(err) => {
                        self.set_notice(err, true);
                        return Task::none();
                    }
                };
                let was_cut = clip.op == FileClipboardOp::Cut;
                let verb = if was_cut { "Moving" } else { "Copying" };
                self.set_notice(format!("{verb} '{}'...", clip.name), false);
                Task::perform(
                    account_ops::paste_item(
                        bin,
                        clip.path,
                        clip.name,
                        clip.is_dir,
                        dest_dir,
                        was_cut,
                    ),
                    move |result| Message::FilePasteFinished {
                        result,
                        in_browser,
                        was_cut,
                    },
                )
            }
            Message::FilePasteFinished {
                result,
                in_browser,
                was_cut,
            } => match result {
                Ok(msg) => {
                    if was_cut {
                        self.file_clipboard = None;
                    }
                    self.push_log("info", &msg, false);
                    self.set_notice(msg, false);
                    if in_browser {
                        self.update(Message::RefreshBrowser)
                    } else {
                        self.update(Message::RefreshDashFiles)
                    }
                }
                Err(err) => {
                    self.push_log("error", &err, false);
                    self.set_notice(err, true);
                    Task::none()
                }
            },
            Message::StartRenameItem {
                path,
                name,
                is_dir,
                in_browser,
            } => {
                self.context_menu = None;
                self.new_folder_draft = None;
                self.rename_item_draft = Some(RenameItemDraft {
                    path,
                    original_name: name.clone(),
                    is_dir,
                    draft: name,
                    in_browser,
                });
                Task::none()
            }
            Message::RenameItemDraftChanged(val) => {
                if let Some(r) = &mut self.rename_item_draft {
                    r.draft = val;
                }
                Task::none()
            }
            Message::CancelRenameItem => {
                self.rename_item_draft = None;
                Task::none()
            }
            Message::SubmitRenameItem => {
                let Some(draft) = self.rename_item_draft.take() else {
                    return Task::none();
                };
                let bin = match self.resolve_engine() {
                    Ok(b) => b,
                    Err(err) => {
                        self.set_notice(err, true);
                        return Task::none();
                    }
                };
                let in_browser = draft.in_browser;
                self.set_notice(format!("Renaming '{}'...", draft.original_name), false);
                Task::perform(
                    account_ops::rename_item(bin, draft.path, draft.draft, draft.is_dir),
                    move |result| Message::FileRenameFinished { result, in_browser },
                )
            }
            Message::FileRenameFinished { result, in_browser } => match result {
                Ok(msg) => {
                    self.push_log("info", &msg, false);
                    self.set_notice(msg, false);
                    if in_browser {
                        self.update(Message::RefreshBrowser)
                    } else {
                        self.update(Message::RefreshDashFiles)
                    }
                }
                Err(err) => {
                    self.push_log("error", &err, false);
                    self.set_notice(err, true);
                    Task::none()
                }
            },
            Message::RequestDeleteItem {
                path,
                name,
                is_dir,
                in_browser,
            } => {
                self.context_menu = None;
                if let Err(err) = account_ops::validate_deletable_path(&path, &self.protected_delete_roots()) {
                    self.set_notice(err, true);
                    return Task::none();
                }
                let kind = if is_dir { "folder" } else { "file" };
                self.confirm_modal = Some(ConfirmModal {
                    title: format!("Delete {kind} '{name}'?"),
                    summary: format!("Target path: {path}"),
                    awareness_text: format!(
                        "I understand this will delete this {kind} and sync the deletion to cloud storage if mounted."
                    ),
                    proceed_label: format!("Delete {kind}"),
                    acknowledged: false,
                    action: ConfirmAction::DeleteItem {
                        path,
                        name,
                        is_dir,
                        in_browser,
                    },
                });
                Task::none()
            }
            Message::FileDeleteFinished { result, in_browser } => match result {
                Ok(msg) => {
                    self.push_log("info", &msg, false);
                    self.set_notice(msg, false);
                    if in_browser {
                        self.browser_selected_path = None;
                        self.update(Message::RefreshBrowser)
                    } else {
                        self.dash_selected_file = None;
                        self.update(Message::RefreshDashFiles)
                    }
                }
                Err(err) => {
                    self.push_log("error", &err, false);
                    self.set_notice(err, true);
                    Task::none()
                }
            },
            Message::CutSelectedShortcut => {
                if self.add_account_modal.is_some() || self.confirm_modal.is_some() {
                    return Task::none();
                }
                if let Some((path, name, is_dir, _)) = self.selected_file_entry_for_shortcuts() {
                    return self.update(Message::FileCut { path, name, is_dir });
                }
                Task::none()
            }
            Message::PasteSelectedShortcut => {
                if self.add_account_modal.is_some() || self.confirm_modal.is_some() {
                    return Task::none();
                }
                if let Some((dest_dir, in_browser)) = self.active_paste_destination() {
                    if self.file_clipboard.is_some() {
                        return self.update(Message::FilePaste {
                            dest_dir,
                            in_browser,
                        });
                    }
                }
                Task::none()
            }
            Message::RenameSelectedShortcut => {
                if self.add_account_modal.is_some() || self.confirm_modal.is_some() {
                    return Task::none();
                }
                if let Some((path, name, is_dir, in_browser)) =
                    self.selected_file_entry_for_shortcuts()
                {
                    return self.update(Message::StartRenameItem {
                        path,
                        name,
                        is_dir,
                        in_browser,
                    });
                }
                Task::none()
            }
            Message::DeleteSelectedShortcut => {
                if self.add_account_modal.is_some() || self.confirm_modal.is_some() {
                    return Task::none();
                }
                if let Some((path, name, is_dir, in_browser)) =
                    self.selected_file_entry_for_shortcuts()
                {
                    return self.update(Message::RequestDeleteItem {
                        path,
                        name,
                        is_dir,
                        in_browser,
                    });
                }
                Task::none()
            }
            Message::InstanceWakeup | Message::TrayEvent(TrayAction::ShowWindow) => {
                if let Some(id) = self.main_window {
                    window::gain_focus(id)
                } else {
                    let (id, open_task) = window::open(default_window_settings());
                    self.main_window = Some(id);
                    open_task.map(move |_| Message::WindowOpened(id))
                }
            }
            Message::TrayEvent(TrayAction::MountAll) => self.update(Message::MountAll),
            Message::TrayEvent(TrayAction::Quit) => self.request_graceful_exit(),
            Message::SelectTab(tab) => {
                self.context_menu = None;
                self.active_tab = tab;
                self.log_shift_held = false;
                Task::none()
            }
            Message::TelemetryTick(now) => {
                self.telemetry_tick_count += 1;
                let mut tasks = Vec::new();
                let mut unhealthy_mounts: Vec<(Uuid, String)> = Vec::new();
                for mount in self.active_mounts.values() {
                    let id = mount.account_id;
                    let port = mount.rc_port;
                    let user = mount.rc_user.clone();
                    let pass = mount.rc_pass.clone();
                    if mount.ready
                        && (now - mount.started_at).num_seconds() >= 12
                        && !platform::is_mount_healthy(&mount.mount_target)
                        && !self.health_restarting.contains(&id)
                    {
                        unhealthy_mounts.push((id, mount.remote_name.clone()));
                        continue;
                    }
                    if port > 0 {
                        tasks.push(Task::perform(
                            async move { rc_client::fetch_vfs_stats(port, &user, &pass).await },
                            move |result| Message::RcStatsLoaded {
                                account_id: id,
                                result,
                            },
                        ));
                    }
                }
                for (id, rname) in unhealthy_mounts {
                    if let Some(handle) = self.active_mounts.get(&id) {
                        self.health_restarting.insert(id);
                        let _ = handle.cancel_tx.send(true);
                        self.push_log(
                            "warn",
                            format!(
                                "[Mount] FUSE mount for '{rname}' became disconnected. Restarting automatically..."
                            ),
                            false,
                        );
                    }
                }
                let total_speed: u64 = self
                    .active_mounts
                    .values()
                    .map(|h| h.telemetry.speed_bytes_per_sec.max(0.0) as u64)
                    .sum();
                if self.sync_speed_history.len() >= 16 {
                    self.sync_speed_history.pop_front();
                }
                self.sync_speed_history.push_back(total_speed);
                if self.telemetry_tick_count.is_multiple_of(6) {
                    self.local_disk_space = platform::local_disk_space("/");
                    let all_remotes: Vec<String> = self
                        .accounts
                        .iter()
                        .map(|a| a.remote_name.clone())
                        .collect();
                    for rname in all_remotes {
                        tasks.push(self.fetch_quota_task_silent(rname));
                    }
                }
                Task::batch(tasks)
            }
            Message::FocusSearch => {
                self.active_tab = Tab::Home;
                text_input::focus(self.search_input_id.clone())
            }
            Message::SearchQueryChanged(q) => {
                self.search_query = q;
                Task::none()
            }
            Message::RefreshShortcut => match self.active_tab {
                Tab::Home => self.update(Message::RefreshDashFiles),
                Tab::Browser => self.update(Message::RefreshBrowser),
                _ => Task::none(),
            },
            Message::HandleEscape => {
                if self.context_menu.is_some() {
                    self.context_menu = None;
                    return Task::none();
                }
                if self.rename_item_draft.is_some() {
                    self.rename_item_draft = None;
                    return Task::none();
                }
                if self.add_account_modal.is_some() {
                    return self.update(Message::CancelAddAccountModal);
                }
                if self.confirm_modal.is_some() {
                    return self.update(Message::ConfirmModalCancel);
                }
                if self.rename_account_draft.is_some() {
                    self.rename_account_draft = None;
                    return Task::none();
                }
                if self.new_folder_draft.is_some() {
                    self.new_folder_draft = None;
                    return Task::none();
                }
                if !self.search_query.is_empty() {
                    self.search_query.clear();
                }
                Task::none()
            }
            Message::LogModifiersChanged(shift) => {
                self.log_shift_held = shift;
                Task::none()
            }
            Message::CopySelectedShortcut => {
                if self.active_tab != Tab::Monitor {
                    if let Some((path, name, is_dir, _)) = self.selected_file_entry_for_shortcuts()
                    {
                        return self.update(Message::FileCopy { path, name, is_dir });
                    }
                }
                if self.selected_log_ids.is_empty() {
                    return Task::none();
                }
                self.update(Message::CopyLogsToClipboard)
            }
            Message::DismissNotice => {
                self.status_notice = None;
                Task::none()
            }
            Message::OpenExternalUrl(url) => {
                if let Err(err) = platform::open_browser_url(&url) {
                    self.set_notice(err, true);
                }
                Task::none()
            }
            Message::CopyTextToClipboard(val) => {
                self.context_menu = None;
                self.set_notice("Copied URL to clipboard.", false);
                iced::clipboard::write(val)
            }

            // Accounts & Multi-Mount Dashboard
            Message::VersionLoaded(res) => {
                match res {
                    Ok(v) => self.engine_version = Some(v),
                    Err(e) => {
                        self.engine_version = None;
                        self.push_log("warn", format!("Sync engine check: {e}"), false);
                    }
                }
                Task::none()
            }
            Message::RefreshRemotes => {
                self.driver_status = platform::check_mount_driver();
                Task::batch([self.fetch_version_task(), self.refresh_remotes_task()])
            }
            Message::RemotesLoaded(req_id, res) => {
                if req_id != self.remotes_request_id {
                    return Task::none();
                }
                self.remotes_loading = false;
                match res {
                    Ok(list) => {
                        let new_discovered = discover_untracked_remotes(
                            &self.accounts,
                            &list,
                            &self.settings.mount_root,
                        );
                        self.remotes = list;
                        let mut tasks = Vec::new();
                        if !new_discovered.is_empty() {
                            let count = new_discovered.len();
                            self.accounts.extend(new_discovered);
                            if self.selected_account_id.is_none() {
                                self.selected_account_id = self.accounts.first().map(|a| a.id);
                            }
                            self.push_log(
                                "info",
                                format!("Imported {count} existing cloud drive(s)."),
                                false,
                            );
                            tasks.push(self.save_accounts_task());
                            let all_remotes: Vec<String> = self
                                .accounts
                                .iter()
                                .map(|a| a.remote_name.clone())
                                .collect();
                            for rname in all_remotes {
                                tasks.push(self.fetch_quota_task_silent(rname));
                            }
                            if let Some(sel) = self.selected_account_id {
                                tasks.push(self.load_dashboard_for_account(sel));
                            }
                        }
                        Task::batch(tasks)
                    }
                    Err(err) => {
                        self.push_log("error", format!("Failed to load remotes: {err}"), false);
                        Task::none()
                    }
                }
            }
            Message::DiscoverExistingRemotes => {
                self.set_notice("Scanning existing cloud drives...", false);
                self.refresh_remotes_task()
            }
            Message::ReconnectAccount(id) => {
                if self.confirm_modal.is_some() {
                    return Task::none();
                }
                let Some(acc) = self.accounts.iter().find(|a| a.id == id).cloned() else {
                    return Task::none();
                };
                if !acc.provider.is_oauth() {
                    self.set_notice(
                        "Only OAuth providers use browser sign-in. Edit WebDAV/S3 credentials if needed.",
                        true,
                    );
                    return Task::none();
                }
                let bin = match self.resolve_engine() {
                    Ok(b) => b,
                    Err(err) => {
                        self.set_notice(err, true);
                        return Task::none();
                    }
                };
                let (cancel_tx, cancel_rx) = watch::channel(false);
                self.oauth_cancel_tx = Some(cancel_tx);
                let remote_name = acc.remote_name.clone();
                let rtype = acc.provider.backend_type().to_string();
                let google_oauth = self.google_oauth_opt();
                let display_name = acc.display_name.clone();
                self.add_account_modal = Some(AddAccountModal {
                    provider: acc.provider.clone(),
                    display_name: display_name.clone(),
                    display_name_edited_manually: true,
                    remote_name: remote_name.clone(),
                    remote_edited_manually: true,
                    mount_target: acc.mount_target.clone(),
                    mount_edited_manually: true,
                    endpoint_url: String::new(),
                    username: String::new(),
                    secret: String::new(),
                    s3_provider: "Other".to_string(),
                    s3_region: String::new(),
                    auto_mount: acc.auto_mount,
                    is_reconnect: true,
                    oauth_mode: OAuthAuthMode::Browser,
                    pasted_token: String::new(),
                    recent_oauth_logs: Vec::new(),
                    stage: AddAccountStage::Working {
                        status: format!("Opening Chromium browser to authorize '{display_name}'..."),
                        auth_url: None,
                    },
                    pending_account: Some(acc),
                });
                Task::run(
                    iced::stream::channel(64, move |sender| {
                        account_ops::reconnect_oauth_account(
                            bin,
                            remote_name,
                            rtype,
                            google_oauth,
                            cancel_rx,
                            sender,
                        )
                    }),
                    Message::OAuthProgress,
                )
            }
            Message::MountAccount(id) => {
                self.reconnect_attempts.remove(&id);
                self.reconnect_due.remove(&id);
                self.health_restarting.remove(&id);
                if let Some(acc) = self.accounts.iter().find(|a| a.id == id) {
                    if matches!(self.quotas.get(&acc.remote_name), Some(QuotaState::AuthRequired)) {
                        return self.update(Message::ReconnectAccount(id));
                    }
                }
                self.mount_account_by_id(id)
            }
            Message::UnmountAccount(id) => {
                self.reconnect_attempts.remove(&id);
                self.reconnect_due.remove(&id);
                self.health_restarting.remove(&id);
                if let Some(handle) = self.active_mounts.get(&id) {
                    let _ = handle.cancel_tx.send(true);
                    self.push_log(
                        "info",
                        format!("[Mount] Unmounting '{}'...", handle.remote_name),
                        false,
                    );
                }
                Task::none()
            }
            Message::MountAll => {
                let unmounted_ids: Vec<Uuid> = self
                    .accounts
                    .iter()
                    .filter(|a| !self.active_mounts.contains_key(&a.id))
                    .map(|a| a.id)
                    .collect();
                let mut tasks = Vec::new();
                for id in unmounted_ids {
                    tasks.push(self.mount_account_by_id(id));
                }
                Task::batch(tasks)
            }
            Message::UnmountAll => {
                self.reconnect_attempts.clear();
                self.reconnect_due.clear();
                self.health_restarting.clear();
                for handle in self.active_mounts.values() {
                    let _ = handle.cancel_tx.send(true);
                }
                if !self.active_mounts.is_empty() {
                    self.push_log("info", "[Mount] Unmounting all active cloud drives...", false);
                }
                Task::none()
            }
            Message::OpenAccountFolder(id) => {
                if let Some(acc) = self.accounts.iter().find(|a| a.id == id).cloned() {
                    if !self.is_mount_ready(id) {
                        self.set_notice(
                            format!(
                                "'{}' is not mounted yet. Mounting now so File Manager shows your live cloud files...",
                                acc.display_name
                            ),
                            false,
                        );
                        return self.update(Message::MountAccount(id));
                    }
                    if let Err(err) = platform::open_in_file_manager(&acc.mount_target) {
                        self.set_notice(err, true);
                    }
                }
                Task::none()
            }
            Message::VfsRefreshed { account_id, result } => {
                match result {
                    Ok(()) => {
                        if self.selected_account_id == Some(account_id)
                            && self.dash_inside_drive
                            && !self.dash_current_path.is_empty()
                        {
                            return self.fetch_dash_files_task_internal(
                                self.dash_current_path.clone(),
                                false,
                            );
                        }
                    }
                    Err(err) => self.set_notice(format!("VFS refresh failed: {err}"), true),
                }
                Task::none()
            }
            Message::MountEvent(ev) => self.handle_mount_event(ev),
            Message::AutoReconnectTick(account_id) => {
                if self.pending_exit || self.active_mounts.contains_key(&account_id) {
                    self.reconnect_due.remove(&account_id);
                    return Task::none();
                }
                let Some(&due) = self.reconnect_due.get(&account_id) else {
                    return Task::none();
                };
                if Utc::now() + chrono::Duration::milliseconds(200) < due {
                    return Task::none();
                }
                self.reconnect_due.remove(&account_id);
                if let Some(acc) = self.accounts.iter().find(|a| a.id == account_id) {
                    if matches!(self.quotas.get(&acc.remote_name), Some(QuotaState::AuthRequired)) {
                        self.reconnect_attempts.remove(&account_id);
                        return Task::none();
                    }
                }
                self.mount_account_by_id(account_id)
            }
            Message::RcStatsLoaded { account_id, result } => {
                match result {
                    Ok(stats) => {
                        let prev_pending = self
                            .prev_pending_uploads
                            .insert(account_id, stats.uploads_in_progress)
                            .unwrap_or(0);
                        let mut reset_retries = false;
                        if let Some(handle) = self.active_mounts.get_mut(&account_id) {
                            handle.telemetry = stats.clone();
                            handle.consecutive_rc_failures = 0;
                            if handle.ready
                                && (Utc::now() - handle.started_at).num_seconds()
                                    >= mount_manager::HEALTHY_RESET_SECS
                            {
                                reset_retries = true;
                            }
                        }
                        if reset_retries {
                            self.reconnect_attempts.remove(&account_id);
                        }
                        if prev_pending > 0 && stats.uploads_in_progress == 0 {
                            self.last_backup_at.insert(account_id, now_hms());
                            self.local_disk_space = platform::local_disk_space("/");
                            let mut tasks = Vec::new();
                            if let Some(acc) = self.accounts.iter().find(|a| a.id == account_id) {
                                let rname = acc.remote_name.clone();
                                tasks.push(self.fetch_quota_task_silent(rname));
                            }
                            if self.dash_inside_drive
                                && self.selected_account_id == Some(account_id)
                                && !self.dash_current_path.is_empty()
                            {
                                tasks.push(self.fetch_dash_files_task_internal(
                                    self.dash_current_path.clone(),
                                    false,
                                ));
                            }
                            return Task::batch(tasks);
                        }
                    }
                    Err(_) => {
                        let mut trigger_restart: Option<String> = None;
                        if let Some(handle) = self.active_mounts.get_mut(&account_id) {
                            if handle.ready
                                && (Utc::now() - handle.started_at).num_seconds() >= 12
                            {
                                handle.consecutive_rc_failures =
                                    handle.consecutive_rc_failures.saturating_add(1);
                                if handle.consecutive_rc_failures
                                    >= mount_manager::RC_FAILURE_RESTART_THRESHOLD
                                    && !self.health_restarting.contains(&account_id)
                                {
                                    trigger_restart = Some(handle.remote_name.clone());
                                    let _ = handle.cancel_tx.send(true);
                                }
                            }
                        }
                        if let Some(rname) = trigger_restart {
                            self.health_restarting.insert(account_id);
                            self.push_log(
                                "warn",
                                format!(
                                    "[Mount] Local control channel unresponsive for '{rname}'. Restarting mount..."
                                ),
                                false,
                            );
                        }
                    }
                }
                Task::none()
            }
            Message::QuotaLoaded {
                remote_name,
                result,
            } => {
                let state = match result {
                    Ok(info) if info.supported => QuotaState::Loaded(info),
                    Ok(_) => QuotaState::Unavailable,
                    Err(err) if account_ops::is_auth_error_message(&err) => {
                        QuotaState::AuthRequired
                    }
                    Err(_) => QuotaState::Unavailable,
                };
                self.quotas.insert(remote_name, state);
                Task::none()
            }
            Message::ToggleThemeMode => {
                self.settings.dark_mode = !self.settings.dark_mode;
                self.save_settings_task()
            }
            Message::ToggleCompactView => {
                self.compact_drive_cards = !self.compact_drive_cards;
                Task::none()
            }
            Message::DashOpenDrive(id) => {
                self.selected_account_id = Some(id);
                self.active_tab = Tab::Home;
                self.dash_inside_drive = true;
                self.new_folder_draft = None;
                self.load_dashboard_for_account(id)
            }
            Message::DashGoThisPc => {
                self.context_menu = None;
                self.rename_item_draft = None;
                self.active_tab = Tab::Home;
                self.dash_inside_drive = false;
                self.dash_current_path.clear();
                self.dash_selected_file = None;
                self.new_folder_draft = None;
                self.local_disk_space = platform::local_disk_space("/");
                let mut tasks = Vec::new();
                let all_remotes: Vec<String> = self
                    .accounts
                    .iter()
                    .map(|a| a.remote_name.clone())
                    .collect();
                for rname in all_remotes {
                    tasks.push(self.fetch_quota_task_silent(rname));
                }
                Task::batch(tasks)
            }
            Message::OpenQuickAccessPath(path) => {
                self.active_tab = Tab::Browser;
                self.update(Message::NavigateTo(path))
            }
            Message::StartNewFolder => {
                if self.active_tab == Tab::Home && self.dash_inside_drive {
                    self.new_folder_draft = Some(String::new());
                } else {
                    self.set_notice("Open a cloud drive first, then click New Folder.", false);
                }
                Task::none()
            }
            Message::NewFolderNameChanged(val) => {
                self.new_folder_draft = Some(val);
                Task::none()
            }
            Message::CancelNewFolder => {
                self.new_folder_draft = None;
                Task::none()
            }
            Message::SubmitNewFolder => {
                let Some(folder_name) = self.new_folder_draft.clone() else {
                    return Task::none();
                };
                let trimmed = folder_name.trim().to_string();
                if trimmed.is_empty() {
                    self.set_notice("Folder name cannot be empty.", true);
                    return Task::none();
                }
                let Some(acc) = self.selected_account().cloned() else {
                    return Task::none();
                };
                let bin = match self.resolve_engine() {
                    Ok(b) => b,
                    Err(err) => {
                        self.set_notice(err, true);
                        return Task::none();
                    }
                };
                let is_mounted = self.is_mount_ready(acc.id);
                let parent_dir = if !self.dash_current_path.is_empty() {
                    self.dash_current_path.clone()
                } else if is_mounted {
                    acc.mount_target.clone()
                } else {
                    format!("{}:", acc.remote_name)
                };
                let is_local_mount = is_mounted && !browser::is_remote_path(&parent_dir);
                self.new_folder_draft = None;
                self.set_notice(format!("Creating folder '{trimmed}'..."), false);
                Task::perform(
                    account_ops::create_remote_dir(bin, parent_dir, trimmed, is_local_mount),
                    Message::NewFolderCreated,
                )
            }
            Message::NewFolderCreated(res) => match res {
                Ok(msg) => {
                    self.push_log("info", &msg, false);
                    self.set_notice(msg, false);
                    self.update(Message::RefreshDashFiles)
                }
                Err(err) => {
                    self.push_log("error", &err, false);
                    self.set_notice(err, true);
                    Task::none()
                }
            },
            Message::StartRenameAccount(id) => {
                if let Some(acc) = self.accounts.iter().find(|a| a.id == id) {
                    self.active_tab = Tab::Home;
                    self.dash_inside_drive = false;
                    self.rename_account_draft = Some((id, acc.display_name.clone()));
                }
                Task::none()
            }
            Message::RenameAccountChanged(val) => {
                if let Some((_, draft)) = &mut self.rename_account_draft {
                    *draft = val;
                }
                Task::none()
            }
            Message::CancelRenameAccount => {
                self.rename_account_draft = None;
                Task::none()
            }
            Message::SubmitRenameAccount => {
                let Some((id, draft)) = self.rename_account_draft.take() else {
                    return Task::none();
                };
                let trimmed = draft.trim().to_string();
                if trimmed.is_empty() {
                    self.set_notice("Account name cannot be empty.", true);
                    return Task::none();
                }
                let mut tasks = Vec::new();
                if let Some((idx, acc)) = self
                    .accounts
                    .iter_mut()
                    .enumerate()
                    .find(|(_, a)| a.id == id)
                {
                    acc.display_name = trimmed;
                    let title = acc.explorer_title(idx);
                    let mount_target = acc.mount_target.clone();
                    let sync_bm = self.settings.sync_file_manager_bookmarks;
                    let mounted = self.active_mounts.contains_key(&id);
                    self.push_log("info", format!("Renamed drive to '{title}'."), false);
                    self.set_notice(format!("Renamed drive to '{title}'."), false);
                    tasks.push(self.save_accounts_task());
                    if sync_bm && mounted {
                        tasks.push(
                            Task::perform(
                                async move {
                                    platform::sync_file_manager_bookmark(
                                        &mount_target,
                                        &title,
                                        true,
                                    )
                                    .await;
                                },
                                |()| (),
                            )
                            .discard(),
                        );
                    }
                }
                Task::batch(tasks)
            }
            Message::EnterKeyShortcut => {
                if self.active_tab == Tab::Home
                    && !self.dash_inside_drive
                    && self.add_account_modal.is_none()
                    && self.confirm_modal.is_none()
                {
                    if let Some(id) = self.selected_account_id {
                        return self.update(Message::DashOpenDrive(id));
                    }
                }
                Task::none()
            }
            Message::DashNavigateTo(path) => {
                self.context_menu = None;
                self.rename_item_draft = None;
                self.dash_inside_drive = true;
                self.push_dash_history(path.clone());
                self.fetch_dash_files_task(path)
            }
            Message::DashNavigateUp => {
                if !self.dash_inside_drive {
                    return Task::none();
                }
                if let Some(parent) = browser::parent_path(&self.dash_current_path) {
                    if let Some(acc) = self.selected_account() {
                        let min_root = if self.is_mount_ready(acc.id) {
                            acc.mount_target.clone()
                        } else {
                            format!("{}:", acc.remote_name)
                        };
                        if parent.len() >= min_root.len() && parent != self.dash_current_path {
                            return self.update(Message::DashNavigateTo(parent));
                        }
                    }
                }
                self.update(Message::DashGoThisPc)
            }
            Message::DashHistoryBack => {
                if self.dash_history_pos > 0 {
                    self.dash_history_pos -= 1;
                    let target = self.dash_history[self.dash_history_pos].clone();
                    return self.fetch_dash_files_task(target);
                }
                Task::none()
            }
            Message::DashHistoryForward => {
                if self.dash_history_pos + 1 < self.dash_history.len() {
                    self.dash_history_pos += 1;
                    let target = self.dash_history[self.dash_history_pos].clone();
                    return self.fetch_dash_files_task(target);
                }
                Task::none()
            }
            Message::DashSelectFile(path) => {
                self.dash_selected_file = Some(path);
                Task::none()
            }
            Message::RefreshDashFiles => {
                self.local_disk_space = platform::local_disk_space("/");
                let mut tasks = Vec::new();
                if let Some(sel_id) = self.selected_account_id {
                    if let Some(handle) = self.active_mounts.get(&sel_id) {
                        if handle.rc_port > 0 {
                            let port = handle.rc_port;
                            let user = handle.rc_user.clone();
                            let pass = handle.rc_pass.clone();
                            tasks.push(Task::perform(
                                async move { rc_client::vfs_refresh(port, &user, &pass).await },
                                move |result| Message::VfsRefreshed {
                                    account_id: sel_id,
                                    result,
                                },
                            ));
                        }
                    }
                }
                if self.dash_inside_drive && !self.dash_current_path.is_empty() {
                    tasks.push(self.fetch_dash_files_task_internal(
                        self.dash_current_path.clone(),
                        false,
                    ));
                }
                let all_remotes: Vec<String> = self
                    .accounts
                    .iter()
                    .map(|a| a.remote_name.clone())
                    .collect();
                for rname in all_remotes {
                    tasks.push(self.fetch_quota_task_silent(rname));
                }
                Task::batch(tasks)
            }
            Message::DashFilesLoaded {
                request_id,
                path,
                result,
            } => {
                if request_id != self.dash_request_id {
                    return Task::none();
                }
                self.dash_current_path = path;
                self.dash_files_state = match result {
                    Ok(entries) => {
                        if let Some(sel) = &self.dash_selected_file {
                            if !entries.iter().any(|e| &e.path == sel) {
                                self.dash_selected_file = None;
                            }
                        }
                        BrowserLoadState::Loaded(entries)
                    }
                    Err(err) => {
                        if account_ops::is_auth_error_message(&err) {
                            if let Some(acc) = self.selected_account() {
                                let rname = acc.remote_name.clone();
                                self.quotas.insert(rname, QuotaState::AuthRequired);
                            }
                        }
                        BrowserLoadState::Error(err)
                    }
                };
                Task::none()
            }
            Message::DashUploadFile(account_id) => Task::perform(pick_file_async(), move |picked| {
                Message::DashUploadPicked(account_id, picked)
            }),
            Message::DashUploadPicked(account_id, maybe_file) => {
                let Some(local_file) = maybe_file else {
                    return Task::none();
                };
                let bin = match self.resolve_engine() {
                    Ok(b) => b,
                    Err(err) => {
                        self.set_notice(err, true);
                        return Task::none();
                    }
                };
                let Some(acc) = self.accounts.iter().find(|a| a.id == account_id) else {
                    return Task::none();
                };
                let is_mounted = self.is_mount_ready(acc.id);
                let dest_dir = if self.dash_inside_drive && !self.dash_current_path.is_empty() {
                    self.dash_current_path.clone()
                } else if is_mounted {
                    acc.mount_target.clone()
                } else {
                    format!("{}:", acc.remote_name)
                };
                let is_local_mount = is_mounted && !browser::is_remote_path(&dest_dir);
                self.set_notice("Uploading file...", false);
                Task::perform(
                    account_ops::upload_local_file(
                        bin,
                        PathBuf::from(local_file),
                        dest_dir,
                        is_local_mount,
                    ),
                    Message::DashUploadFinished,
                )
            }
            Message::DashUploadFinished(res) => {
                match res {
                    Ok(msg) => {
                        self.push_log("info", &msg, false);
                        self.set_notice(msg, false);
                        return self.update(Message::RefreshDashFiles);
                    }
                    Err(err) => {
                        self.push_log("error", &err, false);
                        self.set_notice(err, true);
                    }
                }
                Task::none()
            }
            Message::DashDownloadFile { entry_path } => {
                Task::perform(pick_folder_async(), move |dest_dir| {
                    Message::DashDownloadPicked {
                        source: entry_path.clone(),
                        dest_dir,
                    }
                })
            }
            Message::DashDownloadPicked { source, dest_dir } => {
                let Some(dir) = dest_dir else {
                    return Task::none();
                };
                let bin = match self.resolve_engine() {
                    Ok(b) => b,
                    Err(err) => {
                        self.set_notice(err, true);
                        return Task::none();
                    }
                };
                self.set_notice("Downloading file from cloud...", false);
                Task::perform(
                    account_ops::download_remote_file(bin, source, PathBuf::from(dir)),
                    Message::DashDownloadFinished,
                )
            }
            Message::DashDownloadFinished(res) => {
                match res {
                    Ok(msg) => {
                        self.push_log("info", &msg, false);
                        self.set_notice(msg, false);
                    }
                    Err(err) => {
                        self.push_log("error", &err, false);
                        self.set_notice(err, true);
                    }
                }
                Task::none()
            }
            Message::RequestDeleteAccount(id) => {
                if self.active_mounts.contains_key(&id) {
                    self.set_notice("Unmount this cloud drive before removing the account.", true);
                    return Task::none();
                }
                let Some(acc) = self.accounts.iter().find(|a| a.id == id) else {
                    return Task::none();
                };
                self.confirm_modal = Some(ConfirmModal {
                    title: format!("Remove Account '{}'?", acc.display_name),
                    summary: format!(
                        "This disconnects remote '{}:' from Linux Cloud Drive (mount path '{}').",
                        acc.remote_name, acc.mount_target
                    ),
                    awareness_text: "I understand this removes the account configuration from Linux Cloud Drive (your cloud files will NOT be deleted)."
                        .to_string(),
                    proceed_label: "Yes, Remove Account".to_string(),
                    acknowledged: false,
                    action: ConfirmAction::DeleteAccount {
                        account_id: acc.id,
                        remote_name: acc.remote_name.clone(),
                    },
                });
                Task::none()
            }
            Message::AccountDeleted {
                account_id,
                remote_name,
                result,
            } => {
                if let Err(err) = result {
                    self.push_log(
                        "warn",
                        format!("Remote '{remote_name}' config delete warning: {err}"),
                        false,
                    );
                }
                self.accounts.retain(|a| a.id != account_id);
                self.reconnect_attempts.remove(&account_id);
                self.reconnect_due.remove(&account_id);
                self.health_restarting.remove(&account_id);
                if self.selected_account_id == Some(account_id) {
                    self.selected_account_id = self.accounts.first().map(|a| a.id);
                    self.dash_current_path.clear();
                    self.dash_files_state = BrowserLoadState::Idle;
                }
                self.push_log("info", format!("Removed cloud account '{remote_name}'."), false);
                let save = self.save_accounts_task();
                let mut tasks = vec![save, self.refresh_remotes_task()];
                if let Some(next_id) = self.selected_account_id {
                    tasks.push(self.load_dashboard_for_account(next_id));
                }
                Task::batch(tasks)
            }
            Message::AccountsSaved(seq, res) => {
                self.accounts_saved_seq = self.accounts_saved_seq.max(seq);
                if let Err(err) = res {
                    self.set_notice(err, true);
                }
                if self.ready_to_exit() {
                    return iced::exit();
                }
                Task::none()
            }

            // Add Account Wizard
            Message::OpenAddAccountModal => {
                if self.confirm_modal.is_some() {
                    return Task::none();
                }
                let prov = CloudProvider::GoogleDrive;
                let next_slot = next_available_drive_slot(&self.accounts);
                let default_name = next_slot.to_string();
                let used: HashSet<String> = self
                    .accounts
                    .iter()
                    .map(|a| a.mount_target.clone())
                    .collect();
                let mount_target =
                    default_mount_target(&prov, &default_name, &self.settings.mount_root, &used);
                let remote_name = unique_remote_slug(&self.accounts, &default_name, prov.backend_type());
                self.add_account_modal = Some(AddAccountModal {
                    provider: prov,
                    display_name: default_name,
                    display_name_edited_manually: false,
                    remote_name,
                    remote_edited_manually: false,
                    mount_target,
                    mount_edited_manually: false,
                    endpoint_url: String::new(),
                    username: String::new(),
                    secret: String::new(),
                    s3_provider: "Other".to_string(),
                    s3_region: String::new(),
                    auto_mount: true,
                    is_reconnect: false,
                    oauth_mode: OAuthAuthMode::Browser,
                    pasted_token: String::new(),
                    recent_oauth_logs: Vec::new(),
                    stage: AddAccountStage::Editing,
                    pending_account: None,
                });
                Task::none()
            }
            Message::CancelAddAccountModal => {
                if let Some(tx) = self.oauth_cancel_tx.take() {
                    let _ = tx.send(true);
                }
                self.add_account_modal = None;
                Task::none()
            }
            Message::AddModalSelectProvider(prov) => {
                let accounts_snapshot = &self.accounts;
                let mount_root = &self.settings.mount_root;
                if let Some(m) = &mut self.add_account_modal {
                    m.provider = prov.clone();
                    m.stage = AddAccountStage::Editing;
                    m.recent_oauth_logs.clear();
                    if !m.display_name_edited_manually {
                        m.display_name = next_available_drive_slot(accounts_snapshot).to_string();
                    }
                    if !m.remote_edited_manually {
                        m.remote_name =
                            unique_remote_slug(accounts_snapshot, &m.display_name, prov.backend_type());
                    }
                    if !m.mount_edited_manually {
                        let used: HashSet<String> = accounts_snapshot
                            .iter()
                            .map(|a| a.mount_target.clone())
                            .collect();
                        m.mount_target =
                            default_mount_target(&prov, &m.display_name, mount_root, &used);
                    }
                    if prov == CloudProvider::TeraBoxWebDav && m.endpoint_url.trim().is_empty() {
                        m.endpoint_url = "http://127.0.0.1:5244/dav/terabox".to_string();
                    }
                }
                Task::none()
            }
            Message::AddModalDisplayNameChanged(val) => {
                let accounts_snapshot = &self.accounts;
                let mount_root = &self.settings.mount_root;
                if let Some(m) = &mut self.add_account_modal {
                    m.display_name = val.clone();
                    m.display_name_edited_manually = true;
                    if !m.remote_edited_manually {
                        m.remote_name =
                            unique_remote_slug(accounts_snapshot, &val, m.provider.backend_type());
                    }
                    if !m.mount_edited_manually {
                        let used: HashSet<String> = accounts_snapshot
                            .iter()
                            .map(|a| a.mount_target.clone())
                            .collect();
                        m.mount_target =
                            default_mount_target(&m.provider, &val, mount_root, &used);
                    }
                }
                Task::none()
            }
            Message::AddModalRemoteNameChanged(val) => {
                if let Some(m) = &mut self.add_account_modal {
                    m.remote_name = val;
                    m.remote_edited_manually = true;
                }
                Task::none()
            }
            Message::AddModalMountTargetChanged(val) => {
                if let Some(m) = &mut self.add_account_modal {
                    m.mount_target = val;
                    m.mount_edited_manually = true;
                }
                Task::none()
            }
            Message::AddModalPickMountFolder => {
                Task::perform(pick_folder_async(), Message::AddModalMountPicked)
            }
            Message::AddModalMountPicked(path) => {
                if let Some(p) = path {
                    if let Some(m) = &mut self.add_account_modal {
                        m.mount_target = p;
                        m.mount_edited_manually = true;
                    }
                }
                Task::none()
            }
            Message::AddModalEndpointChanged(v) => {
                if let Some(m) = &mut self.add_account_modal {
                    m.endpoint_url = v;
                }
                Task::none()
            }
            Message::AddModalUsernameChanged(v) => {
                if let Some(m) = &mut self.add_account_modal {
                    m.username = v;
                }
                Task::none()
            }
            Message::AddModalSecretChanged(v) => {
                if let Some(m) = &mut self.add_account_modal {
                    m.secret = v;
                }
                Task::none()
            }
            Message::AddModalS3ProviderChanged(v) => {
                if let Some(m) = &mut self.add_account_modal {
                    m.s3_provider = v;
                }
                Task::none()
            }
            Message::AddModalS3RegionChanged(v) => {
                if let Some(m) = &mut self.add_account_modal {
                    m.s3_region = v;
                }
                Task::none()
            }
            Message::AddModalToggleAutoMount(v) => {
                if let Some(m) = &mut self.add_account_modal {
                    m.auto_mount = v;
                }
                Task::none()
            }
            Message::AddModalAuthModeChanged(mode) => {
                let mut restart_reconnect = None;
                if let Some(m) = &mut self.add_account_modal {
                    if m.oauth_mode == mode {
                        return Task::none();
                    }
                    m.oauth_mode = mode;
                    m.recent_oauth_logs.clear();
                    if mode == OAuthAuthMode::PasteToken {
                        if let Some(tx) = self.oauth_cancel_tx.take() {
                            let _ = tx.send(true);
                        }
                        m.stage = AddAccountStage::Editing;
                    } else if m.is_reconnect {
                        if let Some(acc) = m.pending_account.clone() {
                            restart_reconnect = Some(acc);
                        }
                    } else {
                        m.stage = AddAccountStage::Editing;
                    }
                }
                if let Some(acc) = restart_reconnect {
                    return self.update(Message::ReconnectAccount(acc.id));
                }
                Task::none()
            }
            Message::AddModalPastedTokenChanged(v) => {
                if let Some(m) = &mut self.add_account_modal {
                    m.pasted_token = v;
                    if matches!(m.stage, AddAccountStage::Error(_)) {
                        m.stage = AddAccountStage::Editing;
                    }
                }
                Task::none()
            }
            Message::SubmitReconnectToken => {
                let bin = match self.resolve_engine() {
                    Ok(b) => b,
                    Err(err) => {
                        if let Some(m) = &mut self.add_account_modal {
                            m.stage = AddAccountStage::Error(err);
                        }
                        return Task::none();
                    }
                };
                let Some(m) = &mut self.add_account_modal else {
                    return Task::none();
                };
                let Some(acc) = m.pending_account.clone() else {
                    m.stage = AddAccountStage::Error("No account selected to update.".to_string());
                    return Task::none();
                };
                let token_raw = m.pasted_token.clone();
                if let Err(err) = account_ops::extract_oauth_token_json(&token_raw) {
                    m.stage = AddAccountStage::Error(err);
                    return Task::none();
                }
                m.stage = AddAccountStage::Working {
                    status: "Saving pasted OAuth token via loopback RC...".to_string(),
                    auth_url: None,
                };
                let remote_name = acc.remote_name.clone();
                let rtype = acc.provider.backend_type().to_string();
                let google_oauth = self.google_oauth_opt();
                Task::perform(
                    async move {
                        let res = account_ops::update_oauth_token_account(
                            bin,
                            remote_name,
                            rtype,
                            token_raw,
                            google_oauth,
                        )
                        .await;
                        (acc, res)
                    },
                    |(account, result)| Message::ReconnectTokenApplied { account, result },
                )
            }
            Message::ReconnectTokenApplied { account, result } => match result {
                Ok(()) => {
                    self.add_account_modal = None;
                    self.quotas.remove(&account.remote_name);
                    self.set_notice(format!("Signed in to '{}'.", account.display_name), false);
                    self.selected_account_id = Some(account.id);
                    let mut tasks = vec![
                        self.refresh_remotes_task(),
                        self.load_dashboard_for_account(account.id),
                    ];
                    if account.auto_mount {
                        tasks.push(self.mount_account_by_id(account.id));
                    }
                    Task::batch(tasks)
                }
                Err(err) => {
                    if let Some(m) = &mut self.add_account_modal {
                        m.stage = AddAccountStage::Error(err);
                    }
                    Task::none()
                }
            }
            Message::SubmitAddAccount => {
                let bin = match self.resolve_engine() {
                    Ok(b) => b,
                    Err(err) => {
                        if let Some(m) = &mut self.add_account_modal {
                            m.stage = AddAccountStage::Error(err);
                        }
                        return Task::none();
                    }
                };
                let Some(m) = &mut self.add_account_modal else {
                    return Task::none();
                };
                let remote_name = m.remote_name.trim().to_string();
                let display_name = if m.display_name.trim().is_empty() {
                    remote_name.clone()
                } else {
                    m.display_name.trim().to_string()
                };
                if let Err(err) = security::validate_remote_name(&remote_name) {
                    m.stage = AddAccountStage::Error(err);
                    return Task::none();
                }
                if self
                    .accounts
                    .iter()
                    .any(|a| a.remote_name.eq_ignore_ascii_case(&remote_name))
                {
                    m.stage = AddAccountStage::Error(format!(
                        "Remote ID '{remote_name}' already exists in Linux Cloud Drive."
                    ));
                    return Task::none();
                }
                if let Err(err) = security::validate_mount_path(&m.mount_target) {
                    m.stage = AddAccountStage::Error(err);
                    return Task::none();
                }

                let account = CloudAccount {
                    id: Uuid::new_v4(),
                    provider: m.provider.clone(),
                    remote_name: remote_name.clone(),
                    display_name,
                    mount_target: m.mount_target.trim().to_string(),
                    auto_mount: m.auto_mount,
                    vfs_cache_max_gb: 10,
                    drive_slot: Some(next_available_drive_slot(&self.accounts)),
                    created_at: Utc::now(),
                };
                m.pending_account = Some(account.clone());

                if m.provider.is_oauth() {
                    if m.oauth_mode == OAuthAuthMode::PasteToken {
                        let token_raw = m.pasted_token.clone();
                        if let Err(err) = account_ops::extract_oauth_token_json(&token_raw) {
                            m.stage = AddAccountStage::Error(err);
                            return Task::none();
                        }
                        m.stage = AddAccountStage::Working {
                            status: "Saving OAuth token via loopback RC...".to_string(),
                            auth_url: None,
                        };
                        let rtype = m.provider.backend_type().to_string();
                        let google_oauth = self.google_oauth_opt();
                        return Task::perform(
                            async move {
                                let res = account_ops::create_oauth_token_account(
                                    bin,
                                    remote_name,
                                    rtype,
                                    token_raw,
                                    google_oauth,
                                )
                                .await;
                                (account, res)
                            },
                            |(account, result)| Message::DirectAccountCreated { account, result },
                        );
                    }
                    let (cancel_tx, cancel_rx) = watch::channel(false);
                    self.oauth_cancel_tx = Some(cancel_tx);
                    m.stage = AddAccountStage::Working {
                        status: "Starting browser authorization via Linux Cloud Drive...".to_string(),
                        auth_url: None,
                    };
                    let rtype = m.provider.backend_type().to_string();
                    let google_oauth = self.google_oauth_opt();
                    return Task::run(
                        iced::stream::channel(64, move |sender| {
                            account_ops::create_oauth_account(
                                bin,
                                remote_name,
                                rtype,
                                google_oauth,
                                cancel_rx,
                                sender,
                            )
                        }),
                        Message::OAuthProgress,
                    );
                }

                match m.provider {
                    CloudProvider::TeraBoxWebDav | CloudProvider::WebDav => {
                        let url = m.endpoint_url.trim().to_string();
                        let user = m.username.trim().to_string();
                        let pass = m.secret.clone();
                        m.stage = AddAccountStage::Working {
                            status: "Configuring WebDAV remote via loopback RC...".to_string(),
                            auth_url: None,
                        };
                        Task::perform(
                            async move {
                                let res = account_ops::create_webdav_account(
                                    bin,
                                    remote_name,
                                    url,
                                    user,
                                    pass,
                                )
                                .await;
                                (account, res)
                            },
                            |(account, result)| Message::DirectAccountCreated { account, result },
                        )
                    }
                    CloudProvider::S3 => {
                        let provider = m.s3_provider.clone();
                        let endpoint = m.endpoint_url.clone();
                        let access = m.username.clone();
                        let secret = m.secret.clone();
                        let region = m.s3_region.clone();
                        m.stage = AddAccountStage::Working {
                            status: "Configuring S3 remote via loopback RC...".to_string(),
                            auth_url: None,
                        };
                        Task::perform(
                            async move {
                                let res = account_ops::create_s3_account(
                                    bin,
                                    remote_name,
                                    provider,
                                    endpoint,
                                    access,
                                    secret,
                                    region,
                                )
                                .await;
                                (account, res)
                            },
                            |(account, result)| Message::DirectAccountCreated { account, result },
                        )
                    }
                    _ => {
                        m.stage = AddAccountStage::Error(
                            "Unsupported provider mode in wizard.".to_string(),
                        );
                        Task::none()
                    }
                }
            }
            Message::OAuthProgress(ev) => match ev {
                OAuthEvent::AuthUrl(url) => {
                    if let Some(m) = &mut self.add_account_modal {
                        m.stage = AddAccountStage::Working {
                            status: "Complete Google/Cloud sign-in in your Chromium browser tab (or click Open Browser below):"
                                .to_string(),
                            auth_url: Some(url),
                        };
                    }
                    Task::none()
                }
                OAuthEvent::Log(line) => {
                    if let Some(m) = &mut self.add_account_modal {
                        m.recent_oauth_logs.push(line.clone());
                        if m.recent_oauth_logs.len() > 4 {
                            m.recent_oauth_logs.remove(0);
                        }
                    }
                    self.push_log("info", format!("[OAuth] {line}"), false);
                    Task::none()
                }
                OAuthEvent::Succeeded { remote_name } => {
                    self.oauth_cancel_tx = None;
                    self.push_log(
                        "info",
                        format!("[OAuth] Authorized remote '{remote_name}:'."),
                        false,
                    );
                    if let Some(modal) = self.add_account_modal.take() {
                        if modal.is_reconnect {
                            if let Some(acc) = modal.pending_account {
                                self.quotas.remove(&acc.remote_name);
                                self.set_notice(format!("Signed in to '{}'.", acc.display_name), false);
                                self.selected_account_id = Some(acc.id);
                                let mut tasks = vec![
                                    self.refresh_remotes_task(),
                                    self.load_dashboard_for_account(acc.id),
                                ];
                                if acc.auto_mount {
                                    tasks.push(self.mount_account_by_id(acc.id));
                                }
                                return Task::batch(tasks);
                            }
                            return Task::none();
                        }
                        if let Some(acc) = modal.pending_account {
                            return self.finalize_added_account(acc);
                        }
                    }
                    Task::none()
                }
                OAuthEvent::Failed(err) => {
                    self.oauth_cancel_tx = None;
                    if let Some(m) = &mut self.add_account_modal {
                        m.stage = AddAccountStage::Error(err);
                    }
                    Task::none()
                }
                OAuthEvent::Cancelled => {
                    self.oauth_cancel_tx = None;
                    let keep_for_paste = self
                        .add_account_modal
                        .as_ref()
                        .is_some_and(|m| m.oauth_mode == OAuthAuthMode::PasteToken);
                    if !keep_for_paste {
                        self.add_account_modal = None;
                    }
                    Task::none()
                }
            },
            Message::DirectAccountCreated { account, result } => match result {
                Ok(()) => {
                    self.add_account_modal = None;
                    self.finalize_added_account(account)
                }
                Err(err) => {
                    if let Some(m) = &mut self.add_account_modal {
                        m.stage = AddAccountStage::Error(err);
                    }
                    Task::none()
                }
            },

            // All Files Browser
            Message::BrowserPathChanged(p) => {
                self.browser_path = p;
                Task::none()
            }
            Message::NavigateTo(path) => {
                self.context_menu = None;
                self.rename_item_draft = None;
                let same_path = self.browser_loaded_path == path
                    && matches!(self.browser_state, BrowserLoadState::Loaded(_));
                self.browser_path = path.clone();
                self.browser_target_path = path.clone();
                self.browser_selected_path = None;
                self.browser_expanded_paths.clear();
                self.browser_loading_branches.clear();
                self.browser_request_id += 1;
                if let Some(cached) = self.browser_cache.get(&path) {
                    self.browser_loaded_path = path.clone();
                    self.browser_state = BrowserLoadState::Loaded(cached.clone());
                } else if !same_path {
                    self.browser_state = BrowserLoadState::Loading;
                }
                self.fetch_browser_task(path, self.browser_request_id)
            }
            Message::BrowserSelectPath(path) => {
                self.browser_selected_path = Some(path);
                Task::none()
            }
            Message::BrowserToggleBranch(path) => {
                if self.browser_expanded_paths.remove(&path) {
                    return Task::none();
                }
                self.browser_expanded_paths.insert(path.clone());
                if self.browser_cache.contains_key(&path)
                    || !self.browser_loading_branches.insert(path.clone())
                {
                    return Task::none();
                }
                let Ok(bin) = self.resolve_engine() else {
                    self.browser_loading_branches.remove(&path);
                    return Task::none();
                };
                let req_id = self.browser_request_id;
                Task::perform(
                    async move {
                        let res = browser::list_path(bin, path.clone())
                            .await
                            .map_err(|e| e.to_string());
                        (path, res)
                    },
                    move |(path, result)| Message::BrowserBranchLoaded {
                        request_id: req_id,
                        path,
                        result,
                    },
                )
            }
            Message::BrowserBranchLoaded {
                request_id,
                path,
                result,
            } => {
                if request_id != self.browser_request_id {
                    return Task::none();
                }
                self.browser_loading_branches.remove(&path);
                match result {
                    Ok(entries) => {
                        self.browser_cache.insert(path, entries);
                    }
                    Err(err) => {
                        self.browser_expanded_paths.remove(&path);
                        self.push_log("warn", format!("Failed to expand folder: {err}"), false);
                    }
                }
                Task::none()
            }
            Message::NavigateUp => {
                if let Some(parent) = browser::parent_path(&self.browser_loaded_path) {
                    return self.update(Message::NavigateTo(parent));
                }
                Task::none()
            }
            Message::RefreshBrowser => {
                let target = if matches!(self.browser_state, BrowserLoadState::Error(_)) {
                    self.browser_target_path.clone()
                } else {
                    self.browser_loaded_path.clone()
                };
                self.browser_target_path = target.clone();
                self.browser_selected_path = None;
                self.browser_expanded_paths.clear();
                self.browser_loading_branches.clear();
                let already_loaded = matches!(self.browser_state, BrowserLoadState::Loaded(_))
                    && self.browser_loaded_path == target;
                self.browser_cache.remove(&target);
                self.browser_request_id += 1;
                if !already_loaded {
                    self.browser_state = BrowserLoadState::Loading;
                }
                self.fetch_browser_task(target, self.browser_request_id)
            }
            Message::ToggleShowHiddenFiles => {
                self.show_hidden_files = !self.show_hidden_files;
                Task::none()
            }
            Message::BrowserLoaded {
                request_id,
                path,
                result,
            } => {
                if request_id != self.browser_request_id {
                    return Task::none();
                }
                match result {
                    Ok(entries) => {
                        self.browser_loaded_path = path.clone();
                        if self.browser_path == self.browser_target_path {
                            self.browser_path = path.clone();
                        }
                        self.browser_cache.insert(path, entries.clone());
                        self.browser_state = BrowserLoadState::Loaded(entries);
                    }
                    Err(err) => {
                        self.browser_state = BrowserLoadState::Error(err);
                    }
                }
                Task::none()
            }
            Message::BrowserUploadHere(dest) => Task::perform(pick_file_async(), move |picked| {
                Message::BrowserUploadPicked(dest.clone(), picked)
            }),
            Message::BrowserUploadPicked(dest, maybe_file) => {
                let Some(file) = maybe_file else {
                    return Task::none();
                };
                let bin = match self.resolve_engine() {
                    Ok(b) => b,
                    Err(err) => {
                        self.set_notice(err, true);
                        return Task::none();
                    }
                };
                let is_local = !browser::is_remote_path(&dest);
                Task::perform(
                    account_ops::upload_local_file(bin, PathBuf::from(file), dest, is_local),
                    Message::BrowserUploadFinished,
                )
            }
            Message::BrowserUploadFinished(res) => {
                match res {
                    Ok(msg) => {
                        self.push_log("info", &msg, false);
                        self.set_notice(msg, false);
                        return self.update(Message::RefreshBrowser);
                    }
                    Err(err) => {
                        self.push_log("error", &err, false);
                        self.set_notice(err, true);
                    }
                }
                Task::none()
            }
            Message::ConfirmModalToggleAck(ack) => {
                if let Some(modal) = &mut self.confirm_modal {
                    modal.acknowledged = ack;
                }
                Task::none()
            }
            Message::ConfirmModalProceed => {
                let Some(modal) = self.confirm_modal.take() else {
                    return Task::none();
                };
                if !modal.acknowledged {
                    self.confirm_modal = Some(modal);
                    return Task::none();
                }
                match modal.action {
                    ConfirmAction::DeleteAccount {
                        account_id,
                        remote_name,
                    } => {
                        let bin = match self.resolve_engine() {
                            Ok(b) => b,
                            Err(err) => {
                                self.set_notice(err, true);
                                return Task::none();
                            }
                        };
                        let rname = remote_name.clone();
                        Task::perform(
                            async move {
                                let res = account_ops::delete_remote(bin, remote_name).await;
                                (rname, res)
                            },
                            move |(remote_name, result)| Message::AccountDeleted {
                                account_id,
                                remote_name,
                                result,
                            },
                        )
                    }
                    ConfirmAction::DeleteItem {
                        path,
                        name,
                        is_dir,
                        in_browser,
                    } => {
                        let bin = match self.resolve_engine() {
                            Ok(b) => b,
                            Err(err) => {
                                self.set_notice(err, true);
                                return Task::none();
                            }
                        };
                        let protected = self.protected_delete_roots();
                        self.set_notice(format!("Deleting '{name}'..."), false);
                        Task::perform(
                            account_ops::delete_item(bin, path, is_dir, protected),
                            move |result| Message::FileDeleteFinished { result, in_browser },
                        )
                    }
                }
            }
            Message::ConfirmModalCancel => {
                self.confirm_modal = None;
                Task::none()
            }
            Message::HistorySaved(seq, res) => {
                self.history_saved_seq = self.history_saved_seq.max(seq);
                if let Err(err) = res {
                    self.set_notice(format!("Failed to save history: {err}"), true);
                }
                if self.ready_to_exit() {
                    return iced::exit();
                }
                Task::none()
            }

            // Logs
            Message::SetLogFilter(f) => {
                self.log_filter = f;
                self.logs_copy_feedback = None;
                Task::none()
            }
            Message::ToggleLogSelection(id) => {
                self.logs_copy_feedback = None;
                if self.log_shift_held {
                    if let Some(anchor) = self.last_selected_log_id {
                        let visible_ids: Vec<u64> =
                            logs_view::filtered_visible_logs(self).into_iter().map(|e| e.id).collect();
                        if let (Some(a), Some(b)) = (
                            visible_ids.iter().position(|&x| x == anchor),
                            visible_ids.iter().position(|&x| x == id),
                        ) {
                            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                            for &vid in &visible_ids[lo..=hi] {
                                self.selected_log_ids.insert(vid);
                            }
                            self.last_selected_log_id = Some(id);
                            return Task::none();
                        }
                    }
                }
                if !self.selected_log_ids.remove(&id) {
                    self.selected_log_ids.insert(id);
                }
                self.last_selected_log_id = Some(id);
                Task::none()
            }
            Message::LogTopCountChanged(val) => {
                self.log_top_count = val;
                Task::none()
            }
            Message::SelectTopLogs => {
                if let Ok(count) = self.log_top_count.trim().parse::<usize>() {
                    if count > 0 {
                        let top_ids: Vec<u64> = logs_view::filtered_visible_logs(self)
                            .into_iter()
                            .take(count)
                            .map(|e| e.id)
                            .collect();
                        self.selected_log_ids = top_ids.iter().copied().collect();
                        self.last_selected_log_id = top_ids.last().copied();
                    }
                }
                Task::none()
            }
            Message::ClearLogSelection => {
                self.selected_log_ids.clear();
                self.last_selected_log_id = None;
                self.logs_copy_feedback = None;
                Task::none()
            }
            Message::CopyLogsToClipboard => {
                let visible = logs_view::filtered_visible_logs(self);
                let any_sel = visible.iter().any(|e| self.selected_log_ids.contains(&e.id));
                let chosen: Vec<&LogEntry> = if any_sel {
                    visible
                        .into_iter()
                        .filter(|e| self.selected_log_ids.contains(&e.id))
                        .collect()
                } else {
                    visible
                };
                if chosen.is_empty() {
                    return Task::none();
                }
                let dump: String = chosen
                    .into_iter()
                    .rev()
                    .map(|l| format!("[{}] [{}] {}", l.timestamp, l.level.to_uppercase(), l.message))
                    .collect::<Vec<_>>()
                    .join("\n");
                self.logs_copy_feedback = Some("Copied to clipboard.".to_string());
                iced::clipboard::write(dump)
            }

            // Settings
            Message::SettingsMountRootChanged(v) => {
                self.settings_mount_root_draft = v;
                self.settings_feedback = None;
                Task::none()
            }
            Message::SettingsPickMountRoot => {
                Task::perform(pick_folder_async(), Message::SettingsMountRootPicked)
            }
            Message::SettingsMountRootPicked(p) => {
                if let Some(path) = p {
                    self.settings_mount_root_draft = path;
                }
                Task::none()
            }
            Message::SettingsWriteBackChanged(v) => {
                self.settings_write_back_draft = v;
                Task::none()
            }
            Message::SettingsPollIntervalChanged(v) => {
                self.settings_poll_interval_draft = v;
                Task::none()
            }
            Message::SettingsToggleBookmarks(v) => {
                self.settings.sync_file_manager_bookmarks = v;
                self.save_settings_task()
            }
            Message::SettingsCustomEngineChanged(v) => {
                self.settings_custom_engine_draft = v;
                Task::none()
            }
            Message::SaveSettings => {
                let root = self.settings_mount_root_draft.trim();
                if root.is_empty() || root.contains('\0') {
                    self.settings_feedback = Some("Mount Root directory cannot be empty.".to_string());
                    return Task::none();
                }
                let write_back = self
                    .settings_write_back_draft
                    .trim()
                    .parse::<u32>()
                    .map(|v| v.clamp(1, 60))
                    .unwrap_or(5);
                let poll = self
                    .settings_poll_interval_draft
                    .trim()
                    .parse::<u32>()
                    .map(|v| v.clamp(5, 300))
                    .unwrap_or(15);
                let custom = self.settings_custom_engine_draft.trim();
                let custom_opt = (!custom.is_empty()).then(|| custom.to_string());
                if let Err(err) = account_ops::resolve_engine_binary(custom_opt.as_deref()) {
                    self.settings_feedback = Some(err);
                    return Task::none();
                }

                self.settings.mount_root = root.to_string();
                self.settings.vfs_write_back_secs = write_back;
                self.settings.poll_interval_secs = poll;
                self.settings.custom_engine_path = custom_opt;
                self.settings_feedback =
                    Some("Settings saved. New mounts will use these values.".to_string());
                Task::batch([self.save_settings_task(), self.fetch_version_task()])
            }
            Message::SettingsSaved(seq, res) => {
                self.settings_saved_seq = self.settings_saved_seq.max(seq);
                if let Err(err) = res {
                    self.settings_feedback = Some(err);
                }
                if self.ready_to_exit() {
                    return iced::exit();
                }
                Task::none()
            }
            Message::JumpToOAuthSettings => {
                if let Some(tx) = self.oauth_cancel_tx.take() {
                    let _ = tx.send(true);
                }
                self.add_account_modal = None;
                self.active_tab = Tab::Settings;
                Task::none()
            }
            Message::OpenGoogleCloudConsole => {
                if let Err(err) = platform::open_browser_url("https://console.cloud.google.com/auth/clients") {
                    self.settings_oauth_feedback = Some(err);
                } else {
                    self.settings_oauth_feedback = Some(
                        "Opened Google Cloud Console (Auth Platform > Clients) in Chromium. Create a Desktop App OAuth Client ID named Linux Cloud Drive and import its JSON.".to_string(),
                    );
                }
                Task::none()
            }
            Message::ImportGoogleOAuthJson => {
                self.settings_oauth_feedback = None;
                Task::perform(pick_oauth_json_async(), Message::GoogleOAuthJsonPicked)
            }
            Message::GoogleOAuthJsonPicked(path_opt) => {
                let Some(path) = path_opt else {
                    return Task::none();
                };
                let meta = match std::fs::metadata(&path) {
                    Ok(m) => m,
                    Err(e) => {
                        self.settings_oauth_feedback = Some(format!("Cannot read file metadata: {e}"));
                        return Task::none();
                    }
                };
                if meta.len() > 65_536 {
                    self.settings_oauth_feedback = Some("OAuth JSON file exceeds 64 KB limit.".to_string());
                    return Task::none();
                }
                let raw = match std::fs::read_to_string(&path) {
                    Ok(r) => r,
                    Err(e) => {
                        self.settings_oauth_feedback = Some(format!("Failed to read OAuth JSON: {e}"));
                        return Task::none();
                    }
                };
                match parse_google_oauth_client_json(&raw) {
                    Ok(cfg) => {
                        self.settings_oauth_client_id_draft = cfg.client_id.clone();
                        self.settings_oauth_client_secret_draft = cfg.client_secret.clone();
                        self.settings_oauth_project_id_draft = cfg.project_id.clone().unwrap_or_default();
                        self.google_oauth = cfg;
                        self.settings_oauth_feedback = Some(
                            "Imported OAuth Client JSON. Saving (0600) and syncing Google Drive remotes...".to_string(),
                        );
                        self.save_and_apply_google_oauth_task()
                    }
                    Err(err) => {
                        self.settings_oauth_feedback = Some(err);
                        Task::none()
                    }
                }
            }
            Message::SettingsOAuthClientIdChanged(v) => {
                self.settings_oauth_client_id_draft = v;
                self.settings_oauth_feedback = None;
                Task::none()
            }
            Message::SettingsOAuthClientSecretChanged(v) => {
                self.settings_oauth_client_secret_draft = v;
                self.settings_oauth_feedback = None;
                Task::none()
            }
            Message::SaveGoogleOAuthSettings => {
                let cfg = GoogleOAuthConfig {
                    client_id: self.settings_oauth_client_id_draft.trim().to_string(),
                    client_secret: self.settings_oauth_client_secret_draft.trim().to_string(),
                    project_id: {
                        let p = self.settings_oauth_project_id_draft.trim();
                        (!p.is_empty()).then(|| p.to_string())
                    },
                    account_hint: self.google_oauth.account_hint.clone(),
                };
                if let Err(err) = cfg.validate() {
                    self.settings_oauth_feedback = Some(err);
                    return Task::none();
                }
                if !cfg.is_configured() {
                    self.settings_oauth_feedback = Some(
                        "Enter both Google OAuth Client ID and Client Secret, or click Reset to Default.".to_string(),
                    );
                    return Task::none();
                }
                self.google_oauth = cfg;
                self.settings_oauth_feedback =
                    Some("Saving Google OAuth Console credentials (0600)...".to_string());
                self.save_and_apply_google_oauth_task()
            }
            Message::ClearGoogleOAuthSettings => {
                self.google_oauth = GoogleOAuthConfig::default();
                self.settings_oauth_client_id_draft.clear();
                self.settings_oauth_client_secret_draft.clear();
                self.settings_oauth_project_id_draft.clear();
                self.settings_oauth_feedback =
                    Some("Resetting Google OAuth credentials to default...".to_string());
                self.save_and_apply_google_oauth_task()
            }
            Message::GoogleOAuthSaved(seq, res) => {
                self.oauth_saved_seq = self.oauth_saved_seq.max(seq);
                match res {
                    Ok(updated_count) => {
                        let base = if self.google_oauth.is_configured() {
                            format!(
                                "Saved Google OAuth Console credentials ({}) securely with 0600 permissions.",
                                self.google_oauth.masked_client_id()
                            )
                        } else {
                            "Cleared custom Google OAuth Console credentials (reverted to default OAuth).".to_string()
                        };
                        self.settings_oauth_feedback = Some(if updated_count > 0 {
                            format!("{base} Updated {updated_count} Google Drive remote(s). Reconnect those drives to use the new OAuth app.")
                        } else {
                            base
                        });
                    }
                    Err(err) => {
                        self.settings_oauth_feedback = Some(err);
                    }
                }
                if self.ready_to_exit() {
                    return iced::exit();
                }
                Task::none()
            }
        }
    }

    pub fn view(&self, _window: window::Id) -> Element<'_, Message> {
        let dark = self.settings.dark_mode;
        if let Some(modal) = &self.add_account_modal {
            let next_slot = next_available_drive_slot(&self.accounts);
            return add_account_modal::view(
                modal,
                &self.settings.mount_root,
                &self.google_oauth,
                next_slot,
                dark,
            );
        }
        if let Some(modal) = &self.confirm_modal {
            return confirm_modal::view(modal, dark);
        }

        let c = theme::palette(dark);
        let h_divider = || {
            container(Space::new(Length::Fill, 1))
                .width(Length::Fill)
                .height(Length::Fixed(1.0))
                .style(theme::divider_line)
        };
        let v_divider = || {
            container(Space::new(1, Length::Fill))
                .width(Length::Fixed(1.0))
                .height(Length::Fill)
                .style(theme::divider_line)
        };

        // Top Unified Action Bar (matching Cloud Drive mockup)
        let search_box = container(
            row![
                theme::icon_svg(theme::SEARCH_SVG, 14.0, c.text_muted),
                text_input("Search files, drives, or logs...", &self.search_query)
                    .id(self.search_input_id.clone())
                    .on_input(Message::SearchQueryChanged)
                    .size(12)
                    .padding([5, 4])
                    .style(theme::search_input_style),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .width(Length::Fixed(270.0))
        .padding([2, 10])
        .style(theme::search_box_style);

        let any_unmounted = self
            .accounts
            .iter()
            .any(|a| !self.active_mounts.contains_key(&a.id));

        let mut top_actions = row![
            search_box,
            Space::new(Length::Fill, 1),
            button(
                row![
                    theme::icon_svg(theme::PLUS_SVG, 13.0, c.text_on_accent),
                    text("Add Account").size(12).color(c.text_on_accent),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([7, 13])
            .style(theme::button_primary)
            .on_press(Message::OpenAddAccountModal),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        if let Some(acc) = self.selected_account() {
            top_actions = top_actions.push(
                button(
                    row![
                        theme::icon_svg(theme::UPLOAD_SVG, 13.0, c.text_secondary),
                        text("Upload").size(12),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([7, 12])
                .style(theme::button_secondary)
                .on_press(Message::DashUploadFile(acc.id)),
            );
        }

        if !self.accounts.is_empty() {
            top_actions = top_actions.push(
                button(
                    row![
                        theme::icon_svg(theme::CLOUD_SVG, 13.0, c.text_secondary),
                        text(if any_unmounted {
                            "Mount All"
                        } else {
                            "Unmount All"
                        })
                        .size(12),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([7, 12])
                .style(theme::button_secondary)
                .on_press(if any_unmounted {
                    Message::MountAll
                } else {
                    Message::UnmountAll
                }),
            );
        }

        top_actions = top_actions
            .push(
                button(
                    row![
                        theme::icon_svg(theme::REFRESH_SVG, 13.0, c.text_secondary),
                        text("Scan Drives").size(12),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([7, 12])
                .style(theme::button_secondary)
                .on_press(Message::DiscoverExistingRemotes),
            )
            .push(
                button(
                    row![
                        theme::icon_svg(theme::SETTINGS_SVG, 13.0, c.text_secondary),
                        text("Settings").size(12),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([7, 12])
                .style(theme::button_secondary)
                .on_press(Message::SelectTab(Tab::Settings)),
            )
            .push(theme::with_tooltip(
                button(
                    row![
                        theme::icon_svg(
                            if dark { theme::SUN_SVG } else { theme::MOON_SVG },
                            14.0,
                            c.accent_text
                        ),
                        text(if dark { "Light" } else { "Dark" }).size(12),
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                )
                .padding([7, 11])
                .style(theme::button_secondary)
                .on_press(Message::ToggleThemeMode),
                if dark {
                    "Switch to Light Mode"
                } else {
                    "Switch to Dark Mode"
                },
            ))
            .push(
                button(
                    text(format!(
                        "{} {}",
                        self.accounts.len(),
                        if self.accounts.len() == 1 {
                            "Account"
                        } else {
                            "Accounts"
                        }
                    ))
                    .size(12),
                )
                .padding([7, 12])
                .style(theme::button_secondary)
                .on_press(Message::DashGoThisPc),
            );

        let top_bar = container(top_actions)
            .width(Length::Fill)
            .padding([10, 18])
            .style(theme::topbar_surface);

        // Main Workspace
        let center: Element<'_, Message> = match self.active_tab {
            Tab::Home => dashboard_view::view(self),
            Tab::Browser => browser_view::view(self),
            Tab::Monitor => logs_view::view(self),
            Tab::Settings => settings_view::view(self),
        };

        // Bottom Status Bar
        let (items_label, selected_label) = if self.active_tab == Tab::Home {
            if self.dash_inside_drive {
                let count = match &self.dash_files_state {
                    BrowserLoadState::Loaded(v) => v.len(),
                    _ => 0,
                };
                (
                    format!("{count} items"),
                    if self.dash_selected_file.is_some() {
                        "1 item selected"
                    } else {
                        ""
                    },
                )
            } else {
                (
                    format!("{} items", 1 + self.accounts.len()),
                    if self.selected_account_id.is_some() {
                        "1 item selected"
                    } else {
                        ""
                    },
                )
            }
        } else {
            (format!("{} cloud drives", self.accounts.len()), "")
        };

        let pending_total: u64 = self
            .active_mounts
            .values()
            .map(|h| h.telemetry.uploads_in_progress)
            .sum();
        let speed_total: u64 = self
            .active_mounts
            .values()
            .map(|h| h.telemetry.speed_bytes_per_sec.max(0.0) as u64)
            .sum();
        let rt_label = if self.active_mounts.is_empty() {
            "Realtime backup: Idle".to_string()
        } else if pending_total > 0 {
            format!("Realtime backup: Syncing {pending_total}")
        } else {
            "Realtime backup: Synced".to_string()
        };
        let driver_label = if self.driver_status.available {
            format!("{} Connected", self.driver_status.name)
        } else {
            format!("{} Missing", self.driver_status.name)
        };

        let mut status_left = row![text(items_label).size(11).color(c.text_muted)]
            .spacing(10)
            .align_y(Alignment::Center);
        if !selected_label.is_empty() {
            status_left = status_left
                .push(text("|").size(11).color(c.border_divider))
                .push(text(selected_label).size(11).color(c.text_muted));
        }

        let status_bar = container(
            row![
                status_left,
                Space::new(Length::Fill, 1),
                text(rt_label).size(11).color(if pending_total > 0 {
                    c.status_warning
                } else {
                    c.text_muted
                }),
                text("|").size(11).color(c.border_divider),
                text(driver_label).size(11).color(if self.driver_status.available {
                    c.status_success
                } else {
                    c.status_danger
                }),
                text("|").size(11).color(c.border_divider),
                text(format!("Speed: {}/s", format_bytes(speed_total)))
                    .size(11)
                    .color(c.text_muted),
            ]
            .spacing(10)
            .padding([6, 16])
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .style(theme::statusbar_surface);

        let mut right_items = column![top_bar, h_divider()].width(Length::Fill).height(Length::Fill);
        if self.drag_hover_active {
            let drop_label = self
                .resolve_drop_upload_target()
                .map(|(_, _, label)| format!("Release to upload files or folders to {label}"))
                .unwrap_or_else(|| "Add a cloud account first to upload dropped files.".to_string());
            right_items = right_items.push(
                container(
                    row![
                        theme::icon_svg(theme::UPLOAD_SVG, 16.0, c.accent_text),
                        text(drop_label).size(13).color(c.accent_text),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([12, 20])
                .style(theme::colored_badge_style(
                    c.accent_soft,
                    c.accent_primary,
                    c.accent_text,
                )),
            );
        }
        let right_col = right_items
            .push(center)
            .push(h_divider())
            .push(status_bar);

        let base_ui: Element<'_, Message> = row![sidebar::view(self), v_divider(), right_col]
            .width(Length::Fill)
            .height(Length::Fill)
            .into();

        if let Some(menu) = &self.context_menu {
            let menu_w = 216.0_f32;
            let menu_h = if menu.item.is_some() { 310.0_f32 } else { 170.0_f32 };
            let clamped_x = menu
                .x
                .clamp(8.0, (self.window_size.width - menu_w - 8.0).max(8.0));
            let clamped_y = menu
                .y
                .clamp(8.0, (self.window_size.height - menu_h - 8.0).max(8.0));

            let menu_btn = |label: &'static str,
                            shortcut: &'static str,
                            danger: bool,
                            msg: Option<Message>| {
                button(
                    row![
                        text(label).size(12).width(Length::Fill),
                        text(shortcut).size(10).color(c.text_muted),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([7, 12])
                .style(theme::context_menu_item_button(danger))
                .on_press_maybe(msg)
            };

            let mut items = column![].spacing(2).width(Length::Fill);
            let has_clip = self.file_clipboard.is_some();

            if let Some(item) = &menu.item {
                if item.is_dir {
                    let open_msg = if menu.in_browser {
                        Message::NavigateTo(item.path.clone())
                    } else {
                        Message::DashNavigateTo(item.path.clone())
                    };
                    items = items.push(menu_btn("Open Folder", "Enter", false, Some(open_msg)));
                } else {
                    items = items.push(menu_btn(
                        "Download...",
                        "",
                        false,
                        Some(Message::DashDownloadFile {
                            entry_path: item.path.clone(),
                        }),
                    ));
                }

                items = items.push(h_divider());
                items = items.push(menu_btn(
                    "Copy",
                    "Ctrl+C",
                    false,
                    Some(Message::FileCopy {
                        path: item.path.clone(),
                        name: item.name.clone(),
                        is_dir: item.is_dir,
                    }),
                ));
                items = items.push(menu_btn(
                    "Cut",
                    "Ctrl+X",
                    false,
                    Some(Message::FileCut {
                        path: item.path.clone(),
                        name: item.name.clone(),
                        is_dir: item.is_dir,
                    }),
                ));
                let paste_dest = if item.is_dir {
                    item.path.clone()
                } else {
                    menu.dest_dir.clone()
                };
                items = items.push(menu_btn(
                    if item.is_dir { "Paste Into Folder" } else { "Paste" },
                    "Ctrl+V",
                    false,
                    has_clip.then_some(Message::FilePaste {
                        dest_dir: paste_dest,
                        in_browser: menu.in_browser,
                    }),
                ));
                items = items.push(h_divider());
                items = items.push(menu_btn(
                    "Rename",
                    "F2",
                    false,
                    Some(Message::StartRenameItem {
                        path: item.path.clone(),
                        name: item.name.clone(),
                        is_dir: item.is_dir,
                        in_browser: menu.in_browser,
                    }),
                ));
                items = items.push(menu_btn(
                    "Copy Path",
                    "",
                    false,
                    Some(Message::CopyTextToClipboard(item.path.clone())),
                ));
                items = items.push(h_divider());
                items = items.push(menu_btn(
                    "Delete",
                    "Del",
                    true,
                    Some(Message::RequestDeleteItem {
                        path: item.path.clone(),
                        name: item.name.clone(),
                        is_dir: item.is_dir,
                        in_browser: menu.in_browser,
                    }),
                ));
            } else {
                items = items.push(menu_btn(
                    "Paste",
                    "Ctrl+V",
                    false,
                    has_clip.then_some(Message::FilePaste {
                        dest_dir: menu.dest_dir.clone(),
                        in_browser: menu.in_browser,
                    }),
                ));
                if !menu.in_browser {
                    items = items.push(menu_btn(
                        "New Folder",
                        "",
                        false,
                        Some(Message::StartNewFolder),
                    ));
                    if let Some(acc) = self.selected_account() {
                        items = items.push(menu_btn(
                            "Upload File...",
                            "",
                            false,
                            Some(Message::DashUploadFile(acc.id)),
                        ));
                    }
                } else {
                    items = items.push(menu_btn(
                        "Upload Here...",
                        "",
                        false,
                        Some(Message::BrowserUploadHere(menu.dest_dir.clone())),
                    ));
                }
                items = items.push(h_divider());
                items = items.push(menu_btn(
                    "Refresh",
                    "F5",
                    false,
                    Some(if menu.in_browser {
                        Message::RefreshBrowser
                    } else {
                        Message::RefreshDashFiles
                    }),
                ));
            }

            let card = container(items)
                .width(Length::Fixed(menu_w))
                .padding(6)
                .style(theme::context_menu_card_style);

            let dismiss_layer = mouse_area(Space::new(Length::Fill, Length::Fill))
                .on_press(Message::CloseContextMenu)
                .on_right_press(Message::CloseContextMenu);

            let positioned_menu = container(card)
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(Padding {
                    top: clamped_y,
                    left: clamped_x,
                    right: 0.0,
                    bottom: 0.0,
                });

            return stack![base_ui, dismiss_layer, positioned_menu]
                .width(Length::Fill)
                .height(Length::Fill)
                .into();
        }

        base_ui
    }

    fn set_notice(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_notice = Some(StatusNotice {
            text: security::redact_secrets(&msg.into()),
            is_error,
        });
    }

    fn finalize_added_account(&mut self, acc: CloudAccount) -> Task<Message> {
        let id = acc.id;
        let should_mount = acc.auto_mount;
        let name = acc.display_name.clone();
        self.accounts.push(acc);
        self.selected_account_id = Some(id);
        self.push_log("info", format!("Added cloud account '{name}'."), false);
        self.set_notice(format!("Connected '{name}'."), false);

        let mut tasks = vec![
            self.save_accounts_task(),
            self.refresh_remotes_task(),
            self.load_dashboard_for_account(id),
        ];
        if should_mount {
            tasks.push(self.mount_account_by_id(id));
        }
        Task::batch(tasks)
    }

    fn mount_account_by_id(&mut self, id: Uuid) -> Task<Message> {
        if self.active_mounts.contains_key(&id) {
            return Task::none();
        }
        let Some((acc_idx, acc)) = self
            .accounts
            .iter()
            .enumerate()
            .find(|(_, a)| a.id == id)
            .map(|(i, a)| (i, a.clone()))
        else {
            return Task::none();
        };
        let explorer_title = acc.explorer_title(acc_idx);
        let bin = match self.resolve_engine() {
            Ok(b) => b,
            Err(err) => {
                self.set_notice(err.clone(), true);
                self.push_log("error", format!("[Mount] {err}"), false);
                return Task::none();
            }
        };
        if !self.driver_status.available {
            let msg = format!(
                "{} is not ready: {}",
                self.driver_status.name, self.driver_status.detail
            );
            self.set_notice(msg.clone(), true);
            self.push_log("error", format!("[Mount] {msg}"), false);
            return Task::none();
        }

        let (cancel_tx, cancel_rx) = watch::channel(false);
        self.active_mounts.insert(
            id,
            ActiveMountHandle {
                account_id: id,
                remote_name: acc.remote_name.clone(),
                mount_target: acc.mount_target.clone(),
                pid: 0,
                rc_port: 0,
                rc_user: String::new(),
                rc_pass: String::new(),
                ready: false,
                started_at: Utc::now(),
                consecutive_rc_failures: 0,
                telemetry: VfsTelemetry::default(),
                cancel_tx,
            },
        );
        self.push_log(
            "info",
            format!(
                "[Mount] Mounting '{}' ({}) -> '{}'",
                acc.display_name, acc.remote_name, acc.mount_target
            ),
            false,
        );

        let settings = self.settings.clone();
        Task::run(
            iced::stream::channel(128, move |sender| {
                mount_manager::run_mount(bin, acc, explorer_title, settings, cancel_rx, sender)
            }),
            Message::MountEvent,
        )
    }

    fn handle_mount_event(&mut self, event: MountEvent) -> Task<Message> {
        let account_id = event.account_id;
        match event.kind {
            MountEventKind::Started {
                pid,
                rc_port,
                rc_user,
                rc_pass,
            } => {
                if let Some(handle) = self.active_mounts.get_mut(&account_id) {
                    handle.pid = pid;
                    handle.rc_port = rc_port;
                    handle.rc_user = rc_user;
                    handle.rc_pass = rc_pass;
                    handle.ready = true;
                    handle.started_at = Utc::now();
                    handle.consecutive_rc_failures = 0;
                }
                self.reconnect_due.remove(&account_id);
                self.health_restarting.remove(&account_id);
                self.push_log(
                    "info",
                    format!("[Mount] Realtime drive active (PID {pid}, RC 127.0.0.1:{rc_port})."),
                    false,
                );
                if self.selected_account_id == Some(account_id) {
                    return self.load_dashboard_for_account(account_id);
                }
                Task::none()
            }
            MountEventKind::Log(line) => {
                if account_ops::is_auth_error_message(&line) {
                    if let Some(acc) = self.accounts.iter().find(|a| a.id == account_id) {
                        let rname = acc.remote_name.clone();
                        let dname = acc.display_name.clone();
                        self.quotas.insert(rname, QuotaState::AuthRequired);
                        self.set_notice(
                            format!("Sign-in required for '{dname}'. Click Sign In to authorize your browser token."),
                            true,
                        );
                    }
                }
                let lower = line.to_ascii_lowercase();
                let level = if lower.contains("vfs cache: cleaned:") {
                    "debug"
                } else if lower.contains("error") {
                    "error"
                } else if lower.contains("warning") || lower.contains("notice") {
                    "warn"
                } else {
                    "info"
                };
                self.push_log(level, format!("[Mount] {line}"), false);
                Task::none()
            }
            MountEventKind::Stopped {
                exit_code,
                cancelled,
            } => {
                let removed = self.active_mounts.remove(&account_id);
                let was_health_restart = self.health_restarting.remove(&account_id);
                let user_cancelled = cancelled && !was_health_restart;
                let name = removed
                    .as_ref()
                    .map(|h| h.remote_name.as_str())
                    .unwrap_or("drive");
                let target = removed
                    .as_ref()
                    .map(|h| h.mount_target.as_str())
                    .unwrap_or("-");
                let unexpected = !user_cancelled && (was_health_restart || exit_code != Some(0));
                let msg = if user_cancelled {
                    format!("Unmounted '{name}' ({target}) cleanly.")
                } else if was_health_restart {
                    format!("Restarting unhealthy mount '{name}' ({target}).")
                } else if exit_code == Some(0) {
                    format!("Mount '{name}' ({target}) stopped.")
                } else {
                    format!(
                        "Mount '{name}' ({target}) exited unexpectedly (code {:?}).",
                        exit_code
                    )
                };
                if unexpected {
                    self.set_notice(msg.clone(), true);
                }
                self.push_log(
                    if unexpected { "error" } else { "info" },
                    format!("[Mount] {msg}"),
                    false,
                );
                let save = self.save_history_task();
                if self.ready_to_exit() {
                    return Task::batch([save, iced::exit()]);
                }
                if unexpected {
                    if let Some(retry_task) =
                        self.maybe_schedule_auto_reconnect(account_id, false, &msg)
                    {
                        return Task::batch([save, retry_task]);
                    }
                }
                save
            }
            MountEventKind::FailedToStart(err) => {
                self.active_mounts.remove(&account_id);
                self.health_restarting.remove(&account_id);
                if account_ops::is_auth_error_message(&err) {
                    if let Some(acc) = self.accounts.iter().find(|a| a.id == account_id) {
                        let rname = acc.remote_name.clone();
                        self.quotas.insert(rname, QuotaState::AuthRequired);
                    }
                }
                self.set_notice(err.clone(), true);
                self.push_log("error", format!("[Mount] {err}"), false);
                let save = self.save_history_task();
                if self.ready_to_exit() {
                    return Task::batch([save, iced::exit()]);
                }
                if let Some(retry_task) =
                    self.maybe_schedule_auto_reconnect(account_id, false, &err)
                {
                    return Task::batch([save, retry_task]);
                }
                save
            }
        }
    }

    fn maybe_schedule_auto_reconnect(
        &mut self,
        account_id: Uuid,
        cancelled: bool,
        reason: &str,
    ) -> Option<Task<Message>> {
        let acc = self.accounts.iter().find(|a| a.id == account_id)?;
        let auth_required = account_ops::is_auth_error_message(reason)
            || matches!(self.quotas.get(&acc.remote_name), Some(QuotaState::AuthRequired));
        let non_empty_local = mount_manager::is_non_empty_local_folder_error(reason);
        let next_attempt = self
            .reconnect_attempts
            .get(&account_id)
            .copied()
            .unwrap_or(0)
            .saturating_add(1);
        if !mount_manager::should_auto_reconnect(
            cancelled,
            auth_required,
            non_empty_local,
            self.pending_exit,
            next_attempt,
        ) {
            self.reconnect_due.remove(&account_id);
            return None;
        }
        let delay_secs = mount_manager::reconnect_backoff_secs(next_attempt)?;
        self.reconnect_attempts.insert(account_id, next_attempt);
        self.reconnect_due.insert(
            account_id,
            Utc::now() + chrono::Duration::seconds(delay_secs as i64),
        );
        let display_name = acc.display_name.clone();
        self.push_log(
            "warn",
            format!(
                "[Mount] Auto-reconnect scheduled for '{display_name}' (attempt {next_attempt}/{} in {delay_secs}s).",
                mount_manager::MAX_AUTO_RECONNECT_ATTEMPTS
            ),
            false,
        );
        Some(Task::perform(
            async move {
                tokio::time::sleep(Duration::from_secs(delay_secs)).await;
            },
            move |_| Message::AutoReconnectTick(account_id),
        ))
    }

    fn load_dashboard_for_account(&mut self, id: Uuid) -> Task<Message> {
        let Some(acc) = self.accounts.iter().find(|a| a.id == id).cloned() else {
            return Task::none();
        };
        let is_mounted = self.is_mount_ready(id);
        let root_path = if is_mounted {
            acc.mount_target.clone()
        } else {
            format!("{}:", acc.remote_name)
        };
        self.dash_history = vec![root_path.clone()];
        self.dash_history_pos = 0;

        let files_task = self.fetch_dash_files_task(root_path);
        let quota_task = self.fetch_quota_task(acc.remote_name);
        Task::batch([files_task, quota_task])
    }

    fn push_dash_history(&mut self, path: String) {
        if self.dash_history.get(self.dash_history_pos) == Some(&path) {
            return;
        }
        if self.dash_history_pos + 1 < self.dash_history.len() {
            self.dash_history.truncate(self.dash_history_pos + 1);
        }
        self.dash_history.push(path);
        self.dash_history_pos = self.dash_history.len() - 1;
    }

    fn fetch_dash_files_task(&mut self, path: String) -> Task<Message> {
        let show_loading = should_show_loading_on_refresh(
            &self.dash_current_path,
            &path,
            matches!(self.dash_files_state, BrowserLoadState::Loaded(_)),
        );
        self.fetch_dash_files_task_internal(path, show_loading)
    }

    fn fetch_dash_files_task_internal(
        &mut self,
        path: String,
        show_loading: bool,
    ) -> Task<Message> {
        let bin = match self.resolve_engine() {
            Ok(b) => b,
            Err(err) => {
                self.dash_files_state = BrowserLoadState::Error(err);
                return Task::none();
            }
        };
        self.dash_request_id += 1;
        let req_id = self.dash_request_id;
        self.dash_current_path = path.clone();
        if show_loading {
            self.dash_files_state = BrowserLoadState::Loading;
        }
        Task::perform(
            async move {
                let res = browser::list_path(bin, path.clone())
                    .await
                    .map_err(|e| e.to_string());
                (path, res)
            },
            move |(path, result)| Message::DashFilesLoaded {
                request_id: req_id,
                path,
                result,
            },
        )
    }

    fn fetch_quota_task(&mut self, remote_name: String) -> Task<Message> {
        if !self.quotas.contains_key(&remote_name) {
            self.quotas.insert(remote_name.clone(), QuotaState::Loading);
        }
        self.fetch_quota_task_silent(remote_name)
    }

    fn fetch_quota_task_silent(&mut self, remote_name: String) -> Task<Message> {
        let Ok(bin) = self.resolve_engine() else {
            self.quotas.insert(remote_name, QuotaState::Unavailable);
            return Task::none();
        };
        let rname = remote_name.clone();
        Task::perform(
            async move {
                let res = account_ops::fetch_quota(bin, remote_name).await;
                (rname, res)
            },
            |(remote_name, result)| Message::QuotaLoaded {
                remote_name,
                result,
            },
        )
    }

    fn fetch_version_task(&self) -> Task<Message> {
        let Ok(bin) = self.resolve_engine() else {
            return Task::none();
        };
        Task::perform(account_ops::fetch_engine_version(bin), Message::VersionLoaded)
    }

    fn refresh_remotes_task(&mut self) -> Task<Message> {
        let bin = match self.resolve_engine() {
            Ok(b) => b,
            Err(err) => {
                self.remotes_loading = false;
                return Task::perform(async move { Err(err) }, |res| Message::RemotesLoaded(0, res));
            }
        };
        self.remotes_loading = true;
        self.remotes_request_id += 1;
        let req_id = self.remotes_request_id;
        Task::perform(account_ops::list_remotes_with_types(bin), move |res| {
            Message::RemotesLoaded(req_id, res)
        })
    }

    fn fetch_browser_task(&self, path: String, request_id: u64) -> Task<Message> {
        let bin = match self.resolve_engine() {
            Ok(b) => b,
            Err(err) => {
                return Task::perform(async move { (path, Err(err)) }, move |(path, result)| {
                    Message::BrowserLoaded {
                        request_id,
                        path,
                        result,
                    }
                });
            }
        };
        Task::perform(
            async move {
                let res = browser::list_path(bin, path.clone())
                    .await
                    .map_err(|e| e.to_string());
                (path, res)
            },
            move |(path, result)| Message::BrowserLoaded {
                request_id,
                path,
                result,
            },
        )
    }

    fn save_accounts_task(&mut self) -> Task<Message> {
        self.accounts_save_seq += 1;
        let seq = self.accounts_save_seq;
        let list = self.accounts.clone();
        Task::perform(save_accounts(seq, list), move |res| {
            Message::AccountsSaved(seq, res)
        })
    }

    fn google_oauth_opt(&self) -> Option<GoogleOAuthConfig> {
        self.google_oauth
            .is_configured()
            .then(|| self.google_oauth.clone())
    }

    fn save_and_apply_google_oauth_task(&mut self) -> Task<Message> {
        self.oauth_save_seq += 1;
        let seq = self.oauth_save_seq;
        let cfg = self.google_oauth.clone();
        let bin_opt = self.resolve_engine().ok();
        let gdrive_remotes: Vec<String> = self
            .accounts
            .iter()
            .filter(|a| a.provider == CloudProvider::GoogleDrive)
            .map(|a| a.remote_name.clone())
            .collect();
        Task::perform(
            async move {
                save_google_oauth(seq, cfg.clone()).await?;
                if let Some(bin) = bin_opt {
                    if !gdrive_remotes.is_empty() {
                        return account_ops::apply_google_oauth_to_remotes(
                            bin,
                            gdrive_remotes,
                            cfg,
                        )
                        .await;
                    }
                }
                Ok(0)
            },
            move |res| Message::GoogleOAuthSaved(seq, res),
        )
    }

    fn save_settings_task(&mut self) -> Task<Message> {
        self.settings_save_seq += 1;
        let seq = self.settings_save_seq;
        let cfg = self.settings.clone();
        Task::perform(save_settings(seq, cfg), move |res| {
            Message::SettingsSaved(seq, res)
        })
    }

    fn save_history_task(&mut self) -> Task<Message> {
        self.history_save_seq += 1;
        let seq = self.history_save_seq;
        let logs: Vec<LogEntry> = self.logs.iter().cloned().collect();
        Task::perform(save_history(seq, logs), move |res| {
            Message::HistorySaved(seq, res)
        })
    }

    fn has_pending_saves(&self) -> bool {
        self.accounts_saved_seq < self.accounts_save_seq
            || self.settings_saved_seq < self.settings_save_seq
            || self.oauth_saved_seq < self.oauth_save_seq
            || self.history_saved_seq < self.history_save_seq
    }

    fn ready_to_exit(&self) -> bool {
        self.pending_exit && self.active_mounts.is_empty() && !self.has_pending_saves()
    }

    fn request_graceful_exit(&mut self) -> Task<Message> {
        if self.active_mounts.is_empty() && !self.has_pending_saves() {
            return iced::exit();
        }
        self.pending_exit = true;
        for handle in self.active_mounts.values() {
            let _ = handle.cancel_tx.send(true);
        }
        self.set_notice("Unmounting active drives before exiting...", false);
        Task::none()
    }

    pub fn push_log(&mut self, level: &str, message: impl Into<String>, dry_run: bool) {
        if self.logs.len() >= MAX_LOG_ENTRIES {
            if let Some(evicted) = self.logs.pop_front() {
                self.selected_log_ids.remove(&evicted.id);
                if self.last_selected_log_id == Some(evicted.id) {
                    self.last_selected_log_id = None;
                }
            }
        }
        let message: String = message.into();
        let message = message.replace(crate::engine::binary::ENGINE_BIN, "engine");
        let mut entry = LogEntry::new(now_hms(), level, message, dry_run);
        entry.id = self.next_log_id;
        self.next_log_id += 1;
        self.logs.push_back(entry);
    }
}

fn unique_remote_slug(existing: &[CloudAccount], display_name: &str, prefix: &str) -> String {
    let base = security::sanitize_remote_slug(display_name, prefix);
    if !existing
        .iter()
        .any(|a| a.remote_name.eq_ignore_ascii_case(&base))
    {
        return base;
    }
    for idx in 2..=99 {
        let candidate = format!("{base}_{idx}");
        if !existing
            .iter()
            .any(|a| a.remote_name.eq_ignore_ascii_case(&candidate))
        {
            return candidate;
        }
    }
    format!("{base}_{}", &Uuid::new_v4().simple().to_string()[..6])
}

fn default_window_settings() -> window::Settings {
    let icon = window::icon::from_rgba(
        include_bytes!("../../assets/icon-64.rgba").to_vec(),
        64,
        64,
    )
    .ok();
    #[cfg(target_os = "linux")]
    let platform_specific = window::settings::PlatformSpecific {
        application_id: "linux-cloud-drive".to_string(),
        ..Default::default()
    };
    #[cfg(not(target_os = "linux"))]
    let platform_specific = window::settings::PlatformSpecific::default();

    window::Settings {
        size: iced::Size::new(1320.0, 820.0),
        min_size: Some(iced::Size::new(980.0, 660.0)),
        position: window::Position::Centered,
        exit_on_close_request: false,
        icon,
        platform_specific,
        ..Default::default()
    }
}

async fn pick_folder_async() -> Option<String> {
    rfd::AsyncFileDialog::new()
        .set_title("Select Folder")
        .pick_folder()
        .await
        .map(|handle| handle.path().to_string_lossy().into_owned())
}

async fn pick_file_async() -> Option<String> {
    rfd::AsyncFileDialog::new()
        .set_title("Select File to Upload")
        .pick_file()
        .await
        .map(|handle| handle.path().to_string_lossy().into_owned())
}

async fn pick_oauth_json_async() -> Option<PathBuf> {
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title("Select client_secret_*.json from Google Cloud Console")
        .add_filter("Google OAuth Client JSON", &["json"]);
    if let Some(home) = std::env::var_os("HOME") {
        let dl = PathBuf::from(home).join("Downloads");
        if dl.is_dir() {
            dialog = dialog.set_directory(dl);
        }
    }
    dialog
        .pick_file()
        .await
        .map(|handle| handle.path().to_path_buf())
}

fn now_hms() -> String {
    Local::now().format("%H:%M:%S").to_string()
}

pub fn format_bytes_explorer(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;
    let b = bytes as f64;
    if b >= TB {
        format!("{:.2} TB", b / TB)
    } else if b >= GB {
        let g = b / GB;
        if g >= 100.0 {
            format!("{:.0} GB", g)
        } else {
            format!("{:.1} GB", g)
        }
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut val = bytes as f64;
    let mut idx = 0;
    while val >= 1024.0 && idx < UNITS.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{bytes} B")
    } else {
        format!("{val:.1} {}", UNITS[idx])
    }
}


/// Returns true only when navigating to a new folder or when no entries are currently loaded (prevents list flicker).
pub(crate) fn should_show_loading_on_refresh(
    current_path: &str,
    target_path: &str,
    already_loaded: bool,
) -> bool {
    !already_loaded || current_path != target_path
}

#[cfg(test)]
mod tests {
    use super::should_show_loading_on_refresh;

    #[test]
    fn same_path_refresh_keeps_loaded_list_visible_without_flicker() {
        assert!(!should_show_loading_on_refresh("/mnt/drive/a", "/mnt/drive/a", true));
        assert!(should_show_loading_on_refresh("/mnt/drive/a", "/mnt/drive/b", true));
        assert!(should_show_loading_on_refresh("/mnt/drive/a", "/mnt/drive/a", false));
    }
}
