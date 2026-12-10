pub mod actions;
pub mod events;
pub mod input;
pub mod state;
pub mod text_input;

use std::sync::Arc;
use std::sync::mpsc::Receiver;

use log::{error, info, warn};

use crate::fetch::client::{FetchOptions, HttpClient};
use crate::fetch::discovery::{DiscoveredFeed, discover_feeds};
use crate::fetch::parser::{map_entries, parse_feed};
use crate::fetch::scheduler::{FetchJob, Scheduler};
use crate::i18n::Lang;
use crate::store::models::{Feed, NewFeed, NewGroup};
use crate::util::time::now_timestamp;
use actions::Action;
use events::{DbCommand, DbResponse, DbWorker, DbWorkerError};
use state::AppState;

use tokio::runtime::Runtime;

pub struct RefreshComplete {
    pub refreshed: usize,
    pub updated_entries: i64,
    pub errors: usize,
    pub last_error: Option<String>,
}

enum DiscoveryComplete {
    DirectFeed {
        url: String,
        group_id: Option<i64>,
    },
    Found {
        feeds: Vec<DiscoveredFeed>,
        group_id: Option<i64>,
    },
    NotFound {
        url: String,
    },
    Error {
        message: String,
    },
}

pub struct App {
    pub state: AppState,
    pub lang: Lang,
    pub recent_days: i64,
    db: DbWorker,
    client: HttpClient,
    max_concurrency: usize,
    refresh_rx: Option<Receiver<RefreshComplete>>,
    discovery_rx: Option<Receiver<DiscoveryComplete>>,
    runtime: Arc<Runtime>,
}

impl App {
    pub fn new(
        db: DbWorker,
        lang: Lang,
        recent_days: i64,
        fetch_options: FetchOptions,
    ) -> Result<Self, String> {
        let client = HttpClient::new(fetch_options).map_err(|error| format!("{error}"))?;

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| format!("Failed to create async runtime: {e}"))?;

        Ok(Self {
            state: AppState::default(),
            lang,
            recent_days,
            db,
            client,
            max_concurrency: 8,
            refresh_rx: None,
            discovery_rx: None,
            runtime: Arc::new(runtime),
        })
    }

    pub fn since_cutoff(&self) -> Option<i64> {
        if self.state.recent_only {
            Some(now_timestamp() - self.recent_days * 86400)
        } else {
            None
        }
    }

    pub fn dispatch(&mut self, action: Action) -> Result<(), DbWorkerError> {
        match action {
            // Feeds
            Action::LoadFeeds => {
                let response = self.db.send(DbCommand::ListFeeds)?;
                self.handle_db_response(response);
            }
            Action::AddFeed {
                title,
                url,
                group_id,
            } => self.add_feed(title, url, group_id)?,
            Action::AddDiscoveredFeed { url, group_id } => {
                self.insert_feed(None, url, group_id)?;
            }
            Action::DiscoveryResult { feeds, group_id } => {
                if feeds.len() == 1 {
                    self.insert_feed(None, feeds[0].url.clone(), group_id)?;
                } else {
                    self.state.input_mode =
                        state::InputMode::SelectDiscoveredFeed { feeds, group_id };
                    self.state.modal_selection = 0;
                }
            }
            Action::RenameFeed { id, title } => {
                self.send_and_handle(DbCommand::RenameFeed { id, title })?;
                self.send_and_handle(DbCommand::ListFeeds)?;
            }
            Action::SetFeedUrl { id, url } => {
                if !is_valid_feed_url(&url) {
                    self.state
                        .reduce(Action::DbError(self.lang.invalid_url(&url)));
                    return Ok(());
                }
                let response = self.db.send(DbCommand::SetFeedUrl { id, url })?;
                let succeeded = matches!(response, DbResponse::Ok(Ok(())));
                self.handle_db_response(response);
                self.send_and_handle(DbCommand::ListFeeds)?;
                if succeeded {
                    self.state
                        .reduce(Action::SetStatus(self.lang.feed_url_updated.clone()));
                }
            }
            Action::SetFeedBypassCache { feed_id, bypass } => {
                self.send_and_handle(DbCommand::SetFeedBypassCache { feed_id, bypass })?;
                self.send_and_handle(DbCommand::ListFeeds)?;
            }
            Action::SetFeedArchived { feed_id, archived } => {
                self.send_and_handle(DbCommand::SetFeedArchived { feed_id, archived })?;
                self.send_and_handle(DbCommand::ListFeeds)?;
            }
            Action::DeleteFeed(feed_id) => {
                self.send_and_handle(DbCommand::DeleteFeed(feed_id))?;
                self.send_and_handle(DbCommand::ListFeeds)?;
            }
            Action::RefreshFeeds => self.refresh_feeds()?,
            Action::RefreshFeed(feed_id) => self.refresh_single_feed(feed_id)?,
            Action::RefreshFeedsByGroup(group_id) => self.refresh_feeds_by_group(group_id)?,

            // Entries
            Action::LoadEntriesFiltered {
                feed_id,
                unread_only,
                saved_only,
                since,
            } => {
                self.load_entries_for_feed(feed_id, unread_only, saved_only, since)?;
            }
            Action::LoadAllEntries {
                unread_only,
                saved_only,
                since,
            } => {
                self.load_all_entries(unread_only, saved_only, since)?;
            }
            Action::LoadEntriesForGroup {
                group_id,
                unread_only,
                saved_only,
                since,
            } => {
                self.load_entries_for_group(group_id, unread_only, saved_only, since)?;
            }
            Action::LoadArchivedEntries {
                unread_only,
                saved_only,
                since,
            } => {
                self.load_archived_entries(unread_only, saved_only, since)?;
            }
            Action::SetSearchQuery(query) => self.set_search_query(query)?,
            Action::ToggleUnreadFilter => self.state.reduce(Action::ToggleUnreadFilter),
            Action::ToggleSavedFilter => self.state.reduce(Action::ToggleSavedFilter),

            // Read/save state
            Action::RefreshUnreadCounts => {
                let since = self.since_cutoff();
                self.send_and_handle(DbCommand::UnreadCountsByFeed { since })?;
                self.send_and_handle(DbCommand::UnreadCountAll { since })?;
            }
            Action::MarkRead(id) => {
                self.send_and_handle(DbCommand::MarkRead {
                    entry_id: id,
                    read_at: now_timestamp(),
                })?;
            }
            Action::MarkUnread(id) => self.send_and_handle(DbCommand::MarkUnread(id))?,
            Action::MarkAllUnread(ids) => {
                self.send_and_handle(DbCommand::MarkAllUnread(ids))?;
            }
            Action::MarkAllRead(ids) => {
                self.send_and_handle(DbCommand::MarkAllRead {
                    entry_ids: ids,
                    read_at: now_timestamp(),
                })?;
            }
            Action::MarkFeedRead(id) => {
                self.send_and_handle(DbCommand::MarkFeedRead {
                    feed_id: id,
                    read_at: now_timestamp(),
                })?;
            }
            Action::MarkSaved(id) => {
                self.send_and_handle(DbCommand::MarkSaved {
                    entry_id: id,
                    saved_at: now_timestamp(),
                })?;
            }
            Action::MarkUnsaved(id) => self.send_and_handle(DbCommand::MarkUnsaved(id))?,
            Action::MarkAllSaved(ids) => {
                self.send_and_handle(DbCommand::MarkAllSaved {
                    entry_ids: ids,
                    saved_at: now_timestamp(),
                })?;
            }
            Action::MarkAllUnsaved(ids) => {
                self.send_and_handle(DbCommand::MarkAllUnsaved(ids))?;
            }

            // Groups
            Action::LoadGroups => self.send_and_handle(DbCommand::ListGroups)?,
            Action::AddGroup { name } => {
                let max_pos = self
                    .state
                    .groups
                    .iter()
                    .map(|g| g.position)
                    .max()
                    .unwrap_or(-1);
                let new = NewGroup {
                    name,
                    position: max_pos + 1,
                    created_at: now_timestamp(),
                };
                self.send_and_handle(DbCommand::CreateGroup(new))?;
                self.reload_groups_and_feeds()?;
            }
            Action::DeleteGroup(id) => {
                self.send_and_handle(DbCommand::DeleteGroup(id))?;
                self.reload_groups_and_feeds()?;
            }
            Action::RenameGroup { id, name } => {
                self.send_and_handle(DbCommand::RenameGroup { id, name })?;
                self.reload_groups_and_feeds()?;
            }
            Action::SwapGroupOrder { id_a, id_b } => {
                self.send_and_handle(DbCommand::SwapGroupPositions { id_a, id_b })?;
                self.reload_groups_and_feeds()?;
            }
            Action::AssignFeedToGroup { feed_id, group_id } => {
                self.send_and_handle(DbCommand::SetFeedGroup { feed_id, group_id })?;
                self.reload_groups_and_feeds()?;
            }

            // Pure state
            other => self.state.reduce(other),
        }

        Ok(())
    }

    fn send_and_handle(&mut self, cmd: DbCommand) -> Result<(), DbWorkerError> {
        let response = self.db.send(cmd)?;
        self.handle_db_response(response);
        Ok(())
    }

    fn add_feed(
        &mut self,
        _title: Option<String>,
        url: String,
        group_id: Option<i64>,
    ) -> Result<(), DbWorkerError> {
        if !is_valid_feed_url(&url) {
            self.state
                .reduce(Action::DbError(self.lang.invalid_url(&url)));
            return Ok(());
        }

        if self.discovery_rx.is_some() {
            return Ok(());
        }

        self.state.input_mode = state::InputMode::Discovering;
        self.state
            .reduce(Action::SetStatus(self.lang.discovering.to_string()));

        let client = self.client.clone();
        let runtime = Arc::clone(&self.runtime);
        let (tx, rx) = std::sync::mpsc::channel();
        self.discovery_rx = Some(rx);

        std::thread::spawn(move || {
            let result = runtime.block_on(async {
                let response = client.fetch(&url, None, None).await;
                match response {
                    Ok(resp) => {
                        if let Some(body) = resp.body {
                            if parse_feed(&body).is_ok() {
                                return DiscoveryComplete::DirectFeed { url, group_id };
                            }
                            let html = String::from_utf8_lossy(&body);
                            let feeds = discover_feeds(&html, &url);
                            if feeds.is_empty() {
                                DiscoveryComplete::NotFound { url }
                            } else {
                                DiscoveryComplete::Found { feeds, group_id }
                            }
                        } else {
                            DiscoveryComplete::NotFound { url }
                        }
                    }
                    Err(e) => DiscoveryComplete::Error {
                        message: format!("{e}"),
                    },
                }
            });
            let _ = tx.send(result);
        });

        Ok(())
    }

    fn insert_feed(
        &mut self,
        title: Option<String>,
        url: String,
        group_id: Option<i64>,
    ) -> Result<(), DbWorkerError> {
        let feed = NewFeed {
            title,
            url: url.clone(),
            created_at: now_timestamp(),
        };
        let response = self.db.send(DbCommand::CreateFeed(feed))?;
        let new_feed_id = if let DbResponse::Feed(Ok(ref f)) = response {
            Some(f.id)
        } else {
            None
        };
        self.handle_db_response(response);
        if let (Some(fid), Some(gid)) = (new_feed_id, group_id) {
            self.send_and_handle(DbCommand::SetFeedGroup {
                feed_id: fid,
                group_id: Some(gid),
            })?;
        }
        self.send_and_handle(DbCommand::ListFeeds)?;
        self.refresh_feeds()
    }

    fn load_entries_for_feed(
        &mut self,
        feed_id: i64,
        unread_only: bool,
        saved_only: bool,
        since: Option<i64>,
    ) -> Result<(), DbWorkerError> {
        self.state.viewing_group = false;
        if self.state.selected_feed != Some(feed_id) {
            self.state.reduce(Action::SelectFeed(Some(feed_id)));
        }
        let response = self.db.send(DbCommand::EntriesForFeedFiltered {
            feed_id,
            unread_only,
            saved_only,
            since,
            sort_mode: self.state.sort_mode,
        })?;
        self.handle_db_response(response);
        self.refresh_entry_count(feed_id)
    }

    fn load_all_entries(
        &mut self,
        unread_only: bool,
        saved_only: bool,
        since: Option<i64>,
    ) -> Result<(), DbWorkerError> {
        self.state.viewing_group = true;
        self.state.selected_feed = None;
        self.state.selected_feed_index = None;
        let response = self.db.send(DbCommand::AllEntriesFiltered {
            unread_only,
            saved_only,
            since,
            sort_mode: self.state.sort_mode,
        })?;
        self.handle_db_response(response);
        let count_resp = self.db.send(DbCommand::CountAllEntries)?;
        if let DbResponse::Count(Ok(count)) = count_resp {
            self.state.reduce(Action::UpdateTotalEntryCount(count));
        }
        Ok(())
    }

    fn load_entries_for_group(
        &mut self,
        group_id: Option<i64>,
        unread_only: bool,
        saved_only: bool,
        since: Option<i64>,
    ) -> Result<(), DbWorkerError> {
        self.state.viewing_group = true;
        self.state.selected_feed = None;
        self.state.selected_feed_index = None;
        let response = self.db.send(DbCommand::EntriesForGroupFiltered {
            group_id,
            unread_only,
            saved_only,
            since,
            sort_mode: self.state.sort_mode,
        })?;
        self.handle_db_response(response);
        let count_resp = self.db.send(DbCommand::CountEntriesForGroup(group_id))?;
        if let DbResponse::Count(Ok(count)) = count_resp {
            self.state.reduce(Action::UpdateTotalEntryCount(count));
        }
        Ok(())
    }

    fn load_archived_entries(
        &mut self,
        unread_only: bool,
        saved_only: bool,
        since: Option<i64>,
    ) -> Result<(), DbWorkerError> {
        self.state.viewing_group = true;
        self.state.selected_feed = None;
        self.state.selected_feed_index = None;
        let response = self.db.send(DbCommand::ArchivedEntriesFiltered {
            unread_only,
            saved_only,
            since,
            sort_mode: self.state.sort_mode,
        })?;
        self.handle_db_response(response);
        let count_resp = self.db.send(DbCommand::CountArchivedEntries)?;
        if let DbResponse::Count(Ok(count)) = count_resp {
            self.state.reduce(Action::UpdateTotalEntryCount(count));
        }
        Ok(())
    }

    fn set_search_query(&mut self, query: String) -> Result<(), DbWorkerError> {
        self.state.reduce(Action::SetSearchQuery(query.clone()));
        let since = self.since_cutoff();
        let unread_only = self.state.unread_only;
        let saved_only = self.state.saved_only;

        if self.state.search_query.is_some() {
            // Determine feed_id from current view
            let feed_id = self.state.selected_feed;
            self.send_and_handle(DbCommand::SearchEntries {
                feed_id,
                query,
                unread_only,
                saved_only,
                since,
            })?;
        } else {
            // Query cleared: reload entries for current view
            crate::app::input::dispatch_load_entries(self);
        }
        Ok(())
    }

    fn handle_db_response(&mut self, response: DbResponse) {
        match response {
            DbResponse::Feeds(Ok(feeds)) => self.state.reduce(Action::FeedsLoaded(feeds)),
            DbResponse::Entries(Ok(entries)) => self.state.reduce(Action::EntriesLoaded(entries)),
            DbResponse::Counts(Ok(counts)) => self.state.reduce(Action::UpdateUnreadCounts(counts)),
            DbResponse::Count(Ok(total)) => self.state.reduce(Action::UpdateTotalUnread(total)),
            DbResponse::Feed(Ok(feed)) => {
                self.state
                    .reduce(Action::SetStatus(self.lang.feed_saved(&feed.url)));
            }
            DbResponse::Updated(Ok(count)) => {
                self.state.reduce(Action::SetStatus(format!(
                    "{}: {}",
                    self.lang.updated_entries, count
                )));
            }
            DbResponse::Groups(Ok(groups)) => self.state.reduce(Action::GroupsLoaded(groups)),
            DbResponse::Ok(Ok(())) | DbResponse::Group(Ok(_)) => {}

            DbResponse::Feeds(Err(e))
            | DbResponse::Entries(Err(e))
            | DbResponse::Counts(Err(e))
            | DbResponse::Count(Err(e))
            | DbResponse::Feed(Err(e))
            | DbResponse::Updated(Err(e))
            | DbResponse::Ok(Err(e))
            | DbResponse::Group(Err(e))
            | DbResponse::Groups(Err(e)) => {
                warn!("DB error: {e}");
                self.state.reduce(Action::DbError(e));
            }
        }
    }

    fn refresh_entry_count(&mut self, feed_id: i64) -> Result<(), DbWorkerError> {
        let response = self.db.send(DbCommand::CountEntriesForFeed(feed_id))?;
        if let DbResponse::Count(Ok(count)) = response {
            self.state.reduce(Action::UpdateTotalEntryCount(count));
        }
        Ok(())
    }

    fn reload_groups_and_feeds(&mut self) -> Result<(), DbWorkerError> {
        let response = self.db.send(DbCommand::ListGroups)?;
        self.handle_db_response(response);
        let response = self.db.send(DbCommand::ListFeeds)?;
        self.handle_db_response(response);
        Ok(())
    }

    fn refresh_feeds(&mut self) -> Result<(), DbWorkerError> {
        if self.refresh_rx.is_some() {
            self.state
                .reduce(Action::SetStatus(self.lang.already_refreshing.to_string()));
            return Ok(());
        }

        let response = self.db.send(DbCommand::ListFeeds)?;
        self.handle_db_response(response);
        let feeds: Vec<Feed> = self
            .state
            .feeds
            .iter()
            .filter(|f| !f.archived)
            .cloned()
            .collect();
        if feeds.is_empty() {
            self.state
                .reduce(Action::SetStatus(self.lang.no_feeds_to_refresh.to_string()));
            return Ok(());
        }

        info!("Refreshing {} feeds", feeds.len());
        self.spawn_refresh(feeds)
    }

    fn refresh_single_feed(&mut self, feed_id: i64) -> Result<(), DbWorkerError> {
        if self.refresh_rx.is_some() {
            self.state
                .reduce(Action::SetStatus(self.lang.already_refreshing.to_string()));
            return Ok(());
        }

        let feed = match self.state.feeds.iter().find(|f| f.id == feed_id) {
            Some(f) => f.clone(),
            None => return Ok(()),
        };

        let name = feed
            .custom_title
            .as_deref()
            .or(feed.title.as_deref())
            .unwrap_or(&feed.url);
        info!("Refreshing feed: {name}");
        self.state
            .reduce(Action::SetStatus(self.lang.refreshing_feed(name)));

        self.spawn_refresh(vec![feed])
    }

    fn refresh_feeds_by_group(&mut self, group_id: Option<i64>) -> Result<(), DbWorkerError> {
        if self.refresh_rx.is_some() {
            self.state
                .reduce(Action::SetStatus(self.lang.already_refreshing.to_string()));
            return Ok(());
        }

        let feeds: Vec<Feed> = self
            .state
            .feeds
            .iter()
            .filter(|f| f.group_id == group_id && !f.archived)
            .cloned()
            .collect();

        if feeds.is_empty() {
            self.state
                .reduce(Action::SetStatus(self.lang.no_feeds_to_refresh.to_string()));
            return Ok(());
        }

        info!("Refreshing {} feeds for group {:?}", feeds.len(), group_id);
        self.spawn_refresh(feeds)
    }

    fn spawn_refresh(&mut self, feeds: Vec<Feed>) -> Result<(), DbWorkerError> {
        self.state.refreshing = true;

        let feeds: Arc<Vec<Feed>> = Arc::new(feeds);

        let jobs: Vec<FetchJob> = feeds
            .iter()
            .map(|feed| FetchJob {
                feed_id: feed.id,
                url: feed.url.clone(),
                cache: Some(crate::fetch::client::CacheState {
                    etag: feed.etag.clone(),
                    last_modified: feed.last_modified.clone(),
                }),
                bypass_cache: feed.bypass_cache,
            })
            .collect();

        let client = self.client.clone();
        let db = self.db.clone();
        let max_concurrency = self.max_concurrency;
        let (tx, rx) = std::sync::mpsc::channel();
        self.refresh_rx = Some(rx);

        let runtime = Arc::clone(&self.runtime);

        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let scheduler = Scheduler::new(client, max_concurrency);
                let results = runtime.block_on(scheduler.run(jobs));
                let mut refreshed = 0;
                let mut updated_entries: i64 = 0;
                let mut errors = 0;
                let mut last_error: Option<String> = None;

                for (job, result) in results {
                    match result {
                        Ok(fetch) => {
                            refreshed += 1;
                            let now = now_timestamp();
                            let body = fetch.body;
                            let _ = db.send(DbCommand::UpdateFeedFetchState {
                                feed_id: job.feed_id,
                                etag: fetch.etag,
                                last_modified: fetch.last_modified,
                                last_checked_at: Some(now),
                            });

                            if let Some(body) = body {
                                match parse_feed(&body) {
                                    Ok(parsed) => {
                                        if let Some(feed) =
                                            feeds.iter().find(|f| f.id == job.feed_id)
                                            && let Some(title) = parsed
                                                .title
                                                .as_ref()
                                                .map(|t| t.content.trim().to_string())
                                                .filter(|value| !value.is_empty())
                                            && feed.title.as_deref() != Some(title.as_str())
                                        {
                                            let mut updated_feed = feed.clone();
                                            updated_feed.title = Some(title);
                                            let _ = db.send(DbCommand::UpdateFeed(updated_feed));
                                        }

                                        let entries = map_entries(job.feed_id, &parsed, now);
                                        if let Ok(DbResponse::Updated(Ok(count))) =
                                            db.send(DbCommand::UpsertEntries(entries))
                                        {
                                            updated_entries += count as i64;
                                        }
                                    }
                                    Err(error) => {
                                        errors += 1;
                                        last_error = Some(format!(
                                            "Parse error for {}: {:?}",
                                            job.url, error
                                        ));
                                    }
                                }
                            }
                        }
                        Err(error) => {
                            errors += 1;
                            last_error = Some(format!("Fetch error for {}: {error}", job.url));
                        }
                    }
                }

                RefreshComplete {
                    refreshed,
                    updated_entries,
                    errors,
                    last_error,
                }
            }));

            match result {
                Ok(complete) => {
                    let _ = tx.send(complete);
                }
                Err(panic_info) => {
                    let msg = if let Some(s) = panic_info.downcast_ref::<&str>() {
                        format!("Refresh thread panicked: {s}")
                    } else if let Some(s) = panic_info.downcast_ref::<String>() {
                        format!("Refresh thread panicked: {s}")
                    } else {
                        "Refresh thread panicked with unknown error".to_string()
                    };
                    error!("{msg}");
                    let _ = tx.send(RefreshComplete {
                        refreshed: 0,
                        updated_entries: 0,
                        errors: 1,
                        last_error: Some(msg),
                    });
                }
            }
        });

        Ok(())
    }

    pub fn poll_refresh(&mut self) {
        let result = match &self.refresh_rx {
            Some(rx) => match rx.try_recv() {
                Ok(result) => Some(Ok(result)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err(())),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
            },
            None => None,
        };
        match result {
            Some(Ok(result)) => {
                self.refresh_rx = None;
                self.state.refreshing = false;

                let summary = self.lang.refreshed_summary(
                    result.refreshed,
                    result.updated_entries,
                    result.errors,
                );

                if let Ok(response) = self.db.send(DbCommand::ListFeeds) {
                    self.handle_db_response(response);
                }

                if result.errors > 0 {
                    let message = if let Some(error) = &result.last_error {
                        format!("{summary}. Last error: {error}")
                    } else {
                        summary.clone()
                    };
                    warn!("Refresh completed with errors: {message}");
                    self.state.reduce(Action::DbError(message));
                } else {
                    info!("Refresh completed: {summary}");
                    self.state.reduce(Action::SetStatus(summary));
                }

                let _ = self.refresh_current_entries();
                let _ = self.dispatch(Action::RefreshUnreadCounts);
            }
            Some(Err(())) => {
                error!("Refresh thread crashed unexpectedly");
                self.refresh_rx = None;
                self.state.refreshing = false;
                self.state.reduce(Action::DbError(
                    self.lang.refresh_thread_crashed.to_string(),
                ));
            }
            None => {}
        }
    }

    pub fn cancel_discovery(&mut self) {
        self.discovery_rx = None;
    }

    pub fn poll_discovery(&mut self) {
        let result = match &self.discovery_rx {
            Some(rx) => match rx.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    Some(DiscoveryComplete::Error {
                        message: "Discovery thread crashed".to_string(),
                    })
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
            },
            None => return,
        };
        if let Some(result) = result {
            self.discovery_rx = None;
            match result {
                DiscoveryComplete::DirectFeed { url, group_id } => {
                    let _ = self.insert_feed(None, url, group_id);
                    self.state.input_mode = state::InputMode::None;
                }
                DiscoveryComplete::Found { feeds, group_id } => {
                    let _ = self.dispatch(Action::DiscoveryResult { feeds, group_id });
                }
                DiscoveryComplete::NotFound { url } => {
                    self.state.input_mode = state::InputMode::None;
                    self.state
                        .reduce(Action::DbError(self.lang.no_feed_found(&url)));
                }
                DiscoveryComplete::Error { message } => {
                    self.state.input_mode = state::InputMode::None;
                    self.state.reduce(Action::DbError(message));
                }
            }
        }
    }

    pub fn refreshing(&self) -> bool {
        self.refresh_rx.is_some()
    }

    pub fn discovering(&self) -> bool {
        self.discovery_rx.is_some()
    }

    fn refresh_current_entries(&mut self) -> Result<(), DbWorkerError> {
        let since = self.since_cutoff();
        let unread_only = self.state.unread_only;
        let saved_only = self.state.saved_only;
        let sort_mode = self.state.sort_mode;

        let response = if let Some(feed_id) = self.state.selected_feed {
            if let Some(query) = self.state.search_query.clone() {
                self.db.send(DbCommand::SearchEntries {
                    feed_id: Some(feed_id),
                    query,
                    unread_only,
                    saved_only,
                    since,
                })?
            } else {
                self.db.send(DbCommand::EntriesForFeedFiltered {
                    feed_id,
                    unread_only,
                    saved_only,
                    since,
                    sort_mode,
                })?
            }
        } else if self.state.viewing_group {
            if let Some(row_idx) = self.state.selected_feed_row_index {
                match self.state.feed_rows.get(row_idx).cloned() {
                    Some(state::FeedRow::GroupHeader { group_id, .. }) => {
                        self.db.send(DbCommand::EntriesForGroupFiltered {
                            group_id: Some(group_id),
                            unread_only,
                            saved_only,
                            since,
                            sort_mode,
                        })?
                    }
                    Some(state::FeedRow::UngroupedHeader { .. }) => {
                        self.db.send(DbCommand::EntriesForGroupFiltered {
                            group_id: None,
                            unread_only,
                            saved_only,
                            since,
                            sort_mode,
                        })?
                    }
                    Some(state::FeedRow::ArchivedHeader { .. }) => {
                        self.db.send(DbCommand::ArchivedEntriesFiltered {
                            unread_only,
                            saved_only,
                            since,
                            sort_mode,
                        })?
                    }
                    _ => self.db.send(DbCommand::AllEntriesFiltered {
                        unread_only,
                        saved_only,
                        since,
                        sort_mode,
                    })?,
                }
            } else {
                self.db.send(DbCommand::AllEntriesFiltered {
                    unread_only,
                    saved_only,
                    since,
                    sort_mode,
                })?
            }
        } else {
            return Ok(());
        };

        self.handle_entries_response_merge(response);

        Ok(())
    }

    fn handle_entries_response_merge(&mut self, response: DbResponse) {
        match response {
            DbResponse::Entries(Ok(entries)) => {
                self.state.reduce(Action::EntriesMerged(entries));
            }
            other => self.handle_db_response(other),
        }
    }
}

fn is_valid_feed_url(url: &str) -> bool {
    match url::Url::parse(url.trim()) {
        Ok(parsed) => matches!(parsed.scheme(), "http" | "https") && parsed.host().is_some(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::models::NewFeed;

    pub(crate) fn test_app() -> App {
        let db = DbWorker::start_in_memory().expect("in-memory db");
        App::new(db, Lang::from_code("en"), 30, FetchOptions::default()).expect("app")
    }

    #[test]
    fn poll_refresh_noop_when_not_refreshing() {
        let mut app = test_app();
        assert!(!app.refreshing());
        app.poll_refresh();
        assert!(app.state.status.is_none());
    }

    #[test]
    fn poll_refresh_receives_result() {
        let mut app = test_app();
        let (tx, rx) = std::sync::mpsc::channel();
        app.refresh_rx = Some(rx);
        assert!(app.refreshing());

        tx.send(RefreshComplete {
            refreshed: 3,
            updated_entries: 10,
            errors: 0,
            last_error: None,
        })
        .unwrap();

        app.poll_refresh();

        assert!(!app.refreshing());
        let status = app.state.status.as_ref().expect("status should be set");
        assert_eq!(status.kind, state::StatusKind::Info);
        assert!(status.message.contains("3 feeds"));
        assert!(status.message.contains("10 entries"));
    }

    #[test]
    fn poll_refresh_shows_error_status() {
        let mut app = test_app();
        let (tx, rx) = std::sync::mpsc::channel();
        app.refresh_rx = Some(rx);

        tx.send(RefreshComplete {
            refreshed: 2,
            updated_entries: 5,
            errors: 1,
            last_error: Some("timeout".to_string()),
        })
        .unwrap();

        app.poll_refresh();

        assert!(!app.refreshing());
        let status = app.state.status.as_ref().expect("status should be set");
        assert_eq!(status.kind, state::StatusKind::Error);
        assert!(status.message.contains("1 errors"));
        assert!(status.message.contains("timeout"));
    }

    #[test]
    fn refresh_feeds_rejects_concurrent() {
        let mut app = test_app();
        let (_tx, rx) = std::sync::mpsc::channel();
        app.refresh_rx = Some(rx);

        let result = app.dispatch(Action::RefreshFeeds);
        assert!(result.is_ok());

        let status = app.state.status.as_ref().expect("status should be set");
        assert!(status.message.contains("Already refreshing"));
        assert!(app.refreshing());
    }

    #[test]
    fn refresh_feeds_no_feeds() {
        let mut app = test_app();
        assert!(app.state.feeds.is_empty());

        let result = app.dispatch(Action::RefreshFeeds);
        assert!(result.is_ok());

        let status = app.state.status.as_ref().expect("status should be set");
        assert!(status.message.contains("No feeds to refresh"));
        assert!(!app.refreshing());
    }

    #[test]
    fn refresh_feeds_spawns_background_thread() {
        let mut app = test_app();

        // Add a feed to the DB so refresh has something to work with
        let feed = NewFeed {
            title: Some("Test".to_string()),
            url: "http://invalid.test/feed.xml".to_string(),
            created_at: 0,
        };
        let _ = app.db.send(DbCommand::CreateFeed(feed));
        let _ = app.dispatch(Action::LoadFeeds);
        assert!(!app.state.feeds.is_empty());

        let result = app.dispatch(Action::RefreshFeeds);
        assert!(result.is_ok());
        assert!(app.refreshing());

        // Wait for the background thread to finish (will fail fetching the invalid URL)
        let rx = app.refresh_rx.as_ref().unwrap();
        let complete = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        app.refresh_rx = None;

        // The invalid URL should produce errors
        assert_eq!(complete.errors, 1);
        assert!(complete.last_error.is_some());
    }

    #[test]
    fn refresh_single_feed_spawns_background_thread() {
        let mut app = test_app();

        let feed = NewFeed {
            title: Some("Test Feed".to_string()),
            url: "http://invalid.test/feed.xml".to_string(),
            created_at: 0,
        };
        let _ = app.db.send(DbCommand::CreateFeed(feed));
        let _ = app.dispatch(Action::LoadFeeds);
        let feed_id = app.state.feeds[0].id;

        let result = app.dispatch(Action::RefreshFeed(feed_id));
        assert!(result.is_ok());
        assert!(app.refreshing());

        let status = app.state.status.as_ref().expect("status");
        assert!(status.message.contains("Test Feed"));

        let rx = app.refresh_rx.as_ref().unwrap();
        let complete = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        app.refresh_rx = None;

        assert_eq!(complete.errors, 1);
        assert!(complete.last_error.is_some());
    }

    #[test]
    fn refresh_single_feed_unknown_id_is_noop() {
        let mut app = test_app();
        let result = app.dispatch(Action::RefreshFeed(9999));
        assert!(result.is_ok());
        assert!(!app.refreshing());
    }

    #[test]
    fn refresh_feeds_by_group_filters_correct_feeds() {
        let mut app = test_app();

        let feed1 = NewFeed {
            title: Some("Feed A".to_string()),
            url: "http://invalid.test/a.xml".to_string(),
            created_at: 0,
        };
        let feed2 = NewFeed {
            title: Some("Feed B".to_string()),
            url: "http://invalid.test/b.xml".to_string(),
            created_at: 0,
        };
        let _ = app.db.send(DbCommand::CreateFeed(feed1));
        let _ = app.db.send(DbCommand::CreateFeed(feed2));
        let _ = app.dispatch(Action::LoadFeeds);
        assert_eq!(app.state.feeds.len(), 2);

        // Assign feed A to group 10, feed B stays ungrouped (group_id = None)
        app.state.feeds[0].group_id = Some(10);

        let result = app.dispatch(Action::RefreshFeedsByGroup(Some(10)));
        assert!(result.is_ok());
        assert!(app.refreshing());

        let rx = app.refresh_rx.as_ref().unwrap();
        let complete = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        app.refresh_rx = None;

        // Only 1 feed matched group 10
        assert_eq!(complete.refreshed + complete.errors, 1);
    }

    fn create_test_feed(app: &mut App, url: &str) -> i64 {
        let _ = app.db.send(DbCommand::CreateFeed(NewFeed {
            title: Some(url.to_string()),
            url: url.to_string(),
            created_at: 0,
        }));
        let _ = app.dispatch(Action::LoadFeeds);
        app.state
            .feeds
            .iter()
            .find(|f| f.url == url)
            .map(|f| f.id)
            .expect("feed created")
    }

    #[test]
    fn set_feed_archived_persists_and_reloads_feeds() {
        let mut app = test_app();
        let feed_id = create_test_feed(&mut app, "http://invalid.test/a.xml");

        app.dispatch(Action::SetFeedArchived {
            feed_id,
            archived: true,
        })
        .unwrap();
        assert!(app.state.feeds[0].archived);

        app.dispatch(Action::SetFeedArchived {
            feed_id,
            archived: false,
        })
        .unwrap();
        assert!(!app.state.feeds[0].archived);
    }

    #[test]
    fn refresh_feeds_skips_archived() {
        let mut app = test_app();
        create_test_feed(&mut app, "http://invalid.test/a.xml");
        let archived = create_test_feed(&mut app, "http://invalid.test/b.xml");
        app.dispatch(Action::SetFeedArchived {
            feed_id: archived,
            archived: true,
        })
        .unwrap();

        app.dispatch(Action::RefreshFeeds).unwrap();
        assert!(app.refreshing());

        let rx = app.refresh_rx.as_ref().unwrap();
        let complete = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        app.refresh_rx = None;
        assert_eq!(complete.refreshed + complete.errors, 1);
    }

    #[test]
    fn refresh_feeds_with_only_archived_is_noop() {
        let mut app = test_app();
        let feed_id = create_test_feed(&mut app, "http://invalid.test/a.xml");
        app.dispatch(Action::SetFeedArchived {
            feed_id,
            archived: true,
        })
        .unwrap();

        app.dispatch(Action::RefreshFeeds).unwrap();
        assert!(!app.refreshing());
        let status = app.state.status.as_ref().expect("status");
        assert!(status.message.contains("No feeds to refresh"));
    }

    #[test]
    fn refresh_feeds_by_group_skips_archived() {
        let mut app = test_app();
        create_test_feed(&mut app, "http://invalid.test/a.xml");
        let archived = create_test_feed(&mut app, "http://invalid.test/b.xml");
        app.dispatch(Action::SetFeedArchived {
            feed_id: archived,
            archived: true,
        })
        .unwrap();

        app.dispatch(Action::RefreshFeedsByGroup(None)).unwrap();
        let rx = app.refresh_rx.as_ref().unwrap();
        let complete = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        app.refresh_rx = None;
        assert_eq!(complete.refreshed + complete.errors, 1);
    }

    #[test]
    fn load_archived_entries_shows_only_archived_feeds() {
        let mut app = test_app();
        let active = create_test_feed(&mut app, "http://invalid.test/a.xml");
        let archived = create_test_feed(&mut app, "http://invalid.test/b.xml");
        let entry = |feed_id: i64, guid: &str| crate::store::models::NewEntry {
            feed_id,
            guid: guid.to_string(),
            title: Some(guid.to_string()),
            url: None,
            author: None,
            published_at: None,
            fetched_at: 1,
            summary: None,
            content: None,
            content_text: None,
            hash: None,
        };
        let _ = app.db.send(DbCommand::UpsertEntries(vec![
            entry(active, "a"),
            entry(archived, "b"),
        ]));
        app.dispatch(Action::SetFeedArchived {
            feed_id: archived,
            archived: true,
        })
        .unwrap();

        app.dispatch(Action::LoadArchivedEntries {
            unread_only: false,
            saved_only: false,
            since: None,
        })
        .unwrap();

        assert!(app.state.viewing_group);
        assert_eq!(app.state.entries.len(), 1);
        assert_eq!(app.state.entries[0].feed_id, archived);
        assert_eq!(app.state.total_entry_count, 1);
    }

    #[test]
    fn refresh_feeds_by_group_empty_group_is_noop() {
        let mut app = test_app();

        let feed = NewFeed {
            title: Some("Feed A".to_string()),
            url: "http://invalid.test/a.xml".to_string(),
            created_at: 0,
        };
        let _ = app.db.send(DbCommand::CreateFeed(feed));
        let _ = app.dispatch(Action::LoadFeeds);

        // All feeds are ungrouped (group_id = None), refresh group 99 should find nothing
        let result = app.dispatch(Action::RefreshFeedsByGroup(Some(99)));
        assert!(result.is_ok());
        assert!(!app.refreshing());
    }

    #[test]
    fn refresh_feeds_by_group_none_refreshes_ungrouped() {
        let mut app = test_app();

        let feed1 = NewFeed {
            title: Some("Grouped".to_string()),
            url: "http://invalid.test/a.xml".to_string(),
            created_at: 0,
        };
        let feed2 = NewFeed {
            title: Some("Ungrouped".to_string()),
            url: "http://invalid.test/b.xml".to_string(),
            created_at: 0,
        };
        let _ = app.db.send(DbCommand::CreateFeed(feed1));
        let _ = app.db.send(DbCommand::CreateFeed(feed2));
        let _ = app.dispatch(Action::LoadFeeds);

        // Assign first feed to a group
        app.state.feeds[0].group_id = Some(10);

        // Refresh ungrouped (group_id = None) should only refresh feed2
        let result = app.dispatch(Action::RefreshFeedsByGroup(None));
        assert!(result.is_ok());
        assert!(app.refreshing());

        let rx = app.refresh_rx.as_ref().unwrap();
        let complete = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        app.refresh_rx = None;

        assert_eq!(complete.refreshed + complete.errors, 1);
    }

    #[test]
    fn add_feed_rejects_invalid_url() {
        let mut app = test_app();
        let result = app.dispatch(Action::AddFeed {
            title: Some("Bad".to_string()),
            url: "not-a-url".to_string(),
            group_id: None,
        });
        assert!(result.is_ok());
        let status = app.state.status.as_ref().expect("status");
        assert_eq!(status.kind, state::StatusKind::Error);
        assert!(status.message.contains("Invalid URL"));
    }

    #[test]
    fn add_feed_accepts_valid_url() {
        let mut app = test_app();
        let result = app.dispatch(Action::AddFeed {
            title: Some("Good".to_string()),
            url: "https://example.com/feed.xml".to_string(),
            group_id: None,
        });
        assert!(result.is_ok());
        // Should not be an error status
        let status = app.state.status.as_ref().expect("status");
        assert_eq!(status.kind, state::StatusKind::Info);
    }

    #[test]
    fn set_feed_url_rejects_invalid_url() {
        let mut app = test_app();
        app.dispatch(Action::SetFeedUrl {
            id: 1,
            url: "not-a-url".to_string(),
        })
        .expect("dispatch");
        let status = app.state.status.as_ref().expect("status");
        assert_eq!(status.kind, state::StatusKind::Error);
        assert!(status.message.contains("Invalid URL"));
    }

    #[test]
    fn set_feed_url_updates_feed_in_state() {
        let mut app = test_app();
        app.send_and_handle(DbCommand::CreateFeed(NewFeed {
            title: Some("Sample".to_string()),
            url: "https://example.com/rss".to_string(),
            created_at: 0,
        }))
        .expect("create feed");
        app.dispatch(Action::LoadFeeds).expect("load feeds");
        let feed_id = app.state.feeds[0].id;

        app.dispatch(Action::SetFeedUrl {
            id: feed_id,
            url: "https://example.com/rss?max-results=5".to_string(),
        })
        .expect("dispatch");

        assert_eq!(
            app.state.feeds[0].url,
            "https://example.com/rss?max-results=5"
        );
        let status = app.state.status.as_ref().expect("status");
        assert_eq!(status.kind, state::StatusKind::Info);
        assert_eq!(status.message, app.lang.feed_url_updated);
    }

    #[test]
    fn set_feed_url_duplicate_keeps_db_error_status() {
        let mut app = test_app();
        for url in ["https://example.com/a", "https://example.com/b"] {
            app.send_and_handle(DbCommand::CreateFeed(NewFeed {
                title: Some("Sample".to_string()),
                url: url.to_string(),
                created_at: 0,
            }))
            .expect("create feed");
        }
        app.dispatch(Action::LoadFeeds).expect("load feeds");
        let first_id = app.state.feeds[0].id;

        app.dispatch(Action::SetFeedUrl {
            id: first_id,
            url: "https://example.com/b".to_string(),
        })
        .expect("dispatch");

        let status = app.state.status.as_ref().expect("status");
        assert_eq!(status.kind, state::StatusKind::Error);
        assert_eq!(app.state.feeds[0].url, "https://example.com/a");
    }

    #[test]
    fn url_validation() {
        assert!(is_valid_feed_url("https://example.com/feed"));
        assert!(is_valid_feed_url("http://example.com/rss.xml"));
        assert!(!is_valid_feed_url("ftp://example.com"));
        assert!(!is_valid_feed_url("not a url"));
        assert!(!is_valid_feed_url("https://"));
        assert!(!is_valid_feed_url(""));
    }
}
