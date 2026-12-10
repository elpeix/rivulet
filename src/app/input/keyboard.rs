use crossterm::event::{KeyCode, KeyEvent};

use crate::app::App;
use crate::app::actions::Action;
use crate::app::state::{FeedRow, Focus, InputMode};
use crate::util::open::open_url;
use crate::util::time::now_timestamp;

use super::dispatch_load_entries;

pub(super) fn mark_all_visible_read(app: &mut App) {
    let timestamp = now_timestamp();
    let mut unread_ids = Vec::new();
    let mut deltas: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
    for entry in &mut app.state.entries {
        if entry.read_at.is_none() {
            entry.read_at = Some(timestamp);
            unread_ids.push(entry.id);
            *deltas.entry(entry.feed_id).or_default() += 1;
        }
    }
    if unread_ids.is_empty() {
        return;
    }
    for (feed_id, count) in deltas {
        app.state.adjust_unread_count(feed_id, -count);
    }
    let _ = app.dispatch(Action::MarkAllRead(unread_ids));
}

pub fn handle_key(app: &mut App, key: KeyEvent) -> bool {
    match key.code {
        KeyCode::Char('q') => return true,
        KeyCode::Char('?') => {
            app.state.show_help = !app.state.show_help;
        }
        KeyCode::Tab
            if app.state.focus == Focus::Preview && !app.state.preview_links.is_empty() =>
        {
            let next = match app.state.selected_link_index {
                Some(i) if i + 1 < app.state.preview_links.len() => i + 1,
                Some(_) => 0,
                None => 0,
            };
            app.state.selected_link_index = Some(next);
            scroll_to_selected_link(&mut app.state);
        }
        KeyCode::BackTab
            if app.state.focus == Focus::Preview && !app.state.preview_links.is_empty() =>
        {
            let prev = match app.state.selected_link_index {
                Some(0) => app.state.preview_links.len() - 1,
                Some(i) => i - 1,
                None => app.state.preview_links.len() - 1,
            };
            app.state.selected_link_index = Some(prev);
            scroll_to_selected_link(&mut app.state);
        }
        KeyCode::Char('1') => {
            let _ = app.dispatch(Action::FocusFeeds);
        }
        KeyCode::Char('2') => {
            let _ = app.dispatch(Action::FocusEntries);
        }
        KeyCode::Char('3') => {
            let _ = app.dispatch(Action::FocusPreview);
        }
        KeyCode::Left | KeyCode::Char('h') => match app.state.focus {
            Focus::Preview => {
                app.state.selected_link_index = None;
                let _ = app.dispatch(Action::FocusEntries);
            }
            Focus::Entries => {
                let _ = app.dispatch(Action::FocusFeeds);
            }
            Focus::Feeds => {}
        },
        KeyCode::Right | KeyCode::Char('l') => match app.state.focus {
            Focus::Feeds => {
                let _ = app.dispatch(Action::FocusEntries);
            }
            Focus::Entries => {
                let _ = app.dispatch(Action::FocusPreview);
            }
            Focus::Preview => {}
        },
        KeyCode::Char('H') => {
            let _ = app.dispatch(Action::ResizePanel(-1));
        }
        KeyCode::Char('L') => {
            let _ = app.dispatch(Action::ResizePanel(1));
        }
        KeyCode::Char('w') => {
            let _ = app.dispatch(Action::ToggleLayout);
            crate::config::Config::save_layout(app.state.layout_mode);
        }
        KeyCode::Up | KeyCode::Char('k') => {
            let _ = app.dispatch(Action::MoveUp);
            if app.state.focus == Focus::Feeds {
                dispatch_load_entries(app);
            }
        }
        KeyCode::Down | KeyCode::Char('j') => {
            let _ = app.dispatch(Action::MoveDown);
            if app.state.focus == Focus::Feeds {
                dispatch_load_entries(app);
            }
        }
        KeyCode::PageUp | KeyCode::Char('K') => {
            let _ = app.dispatch(Action::PageUp);
        }
        KeyCode::PageDown | KeyCode::Char('J') => {
            let _ = app.dispatch(Action::PageDown);
        }
        KeyCode::Home | KeyCode::Char('g') => {
            let _ = app.dispatch(Action::ScrollTop);
            if app.state.focus == Focus::Feeds {
                dispatch_load_entries(app);
            }
        }
        KeyCode::End | KeyCode::Char('G') => {
            let _ = app.dispatch(Action::ScrollBottom);
            if app.state.focus == Focus::Feeds {
                dispatch_load_entries(app);
            }
        }
        KeyCode::Enter => match app.state.focus {
            Focus::Feeds => {
                dispatch_load_entries(app);
                let _ = app.dispatch(Action::FocusEntries);
            }
            Focus::Entries => {
                if app.state.selected_entry.is_some() {
                    let _ = app.dispatch(Action::FocusPreview);
                }
            }
            Focus::Preview => {
                open_selected_link_or_entry(app);
            }
        },
        KeyCode::Char(' ') => match app.state.focus {
            Focus::Feeds => {
                if let Some(row_idx) = app.state.selected_feed_row_index {
                    match app.state.feed_rows.get(row_idx) {
                        Some(FeedRow::GroupHeader { group_id, .. }) => {
                            let gid = *group_id;
                            let _ = app.dispatch(Action::ToggleGroupCollapse(gid));
                        }
                        Some(FeedRow::ArchivedHeader { .. }) => {
                            let _ = app.dispatch(Action::ToggleArchivedCollapse);
                        }
                        _ => {}
                    }
                }
            }
            Focus::Entries => {
                if let Some(entry_id) = app.state.selected_entry {
                    if !app.state.selected_entries.remove(&entry_id) {
                        app.state.selected_entries.insert(entry_id);
                    }
                }
            }
            Focus::Preview => {}
        },
        KeyCode::Char('r') => {
            let action = app.state.contextual_refresh_action();
            let _ = app.dispatch(action);
        }
        KeyCode::Char('f') => {
            let _ = app.dispatch(Action::ToggleUnreadFilter);
            dispatch_load_entries(app);
        }
        KeyCode::Char('b') => {
            let _ = app.dispatch(Action::ToggleSavedFilter);
            dispatch_load_entries(app);
        }
        KeyCode::Char('.') => {
            app.state.hide_read_feeds = !app.state.hide_read_feeds;
            app.state.rebuild_feed_rows();
            crate::config::Config::save_hide_read_feeds(app.state.hide_read_feeds);
            let msg = if app.state.hide_read_feeds {
                app.lang.filter_hide_read.to_string()
            } else {
                app.lang.filter_show_read.to_string()
            };
            let _ = app.dispatch(Action::SetStatus(msg));
        }
        KeyCode::Char('t') => {
            app.state.recent_only = !app.state.recent_only;
            let msg = if app.state.recent_only {
                app.lang.filter_recent_days(app.recent_days)
            } else {
                app.lang.filter_all_time.to_string()
            };
            let _ = app.dispatch(Action::SetStatus(msg));
            let _ = app.dispatch(Action::RefreshUnreadCounts);
            dispatch_load_entries(app);
        }
        KeyCode::Char('m') => {
            if !app.state.selected_entries.is_empty() {
                let ids: Vec<i64> = app.state.selected_entries.iter().copied().collect();
                let timestamp = now_timestamp();
                let any_unread = ids.iter().any(|id| {
                    app.state
                        .entry_position(*id)
                        .map(|i| app.state.entries[i].read_at.is_none())
                        .unwrap_or(false)
                });
                if any_unread {
                    for &id in &ids {
                        if let Some(idx) = app.state.entry_position(id) {
                            if app.state.entries[idx].read_at.is_none() {
                                let feed_id = app.state.entries[idx].feed_id;
                                app.state.entries[idx].read_at = Some(timestamp);
                                app.state.adjust_unread_count(feed_id, -1);
                            }
                        }
                    }
                    let _ = app.dispatch(Action::MarkAllRead(ids));
                } else {
                    for &id in &ids {
                        if let Some(idx) = app.state.entry_position(id) {
                            let feed_id = app.state.entries[idx].feed_id;
                            app.state.entries[idx].read_at = None;
                            app.state.adjust_unread_count(feed_id, 1);
                        }
                    }
                    let _ = app.dispatch(Action::MarkAllUnread(ids));
                }
                app.state.selected_entries.clear();
            } else if let Some(entry_id) = app.state.selected_entry {
                if let Some(idx) = app.state.entry_position(entry_id) {
                    let feed_id = app.state.entries[idx].feed_id;
                    if app.state.entries[idx].read_at.is_none() {
                        app.state.entries[idx].read_at = Some(now_timestamp());
                        let _ = app.dispatch(Action::MarkRead(entry_id));
                        app.state.adjust_unread_count(feed_id, -1);
                    } else {
                        app.state.entries[idx].read_at = None;
                        let _ = app.dispatch(Action::MarkUnread(entry_id));
                        app.state.adjust_unread_count(feed_id, 1);
                    }
                }
            }
        }
        KeyCode::Char('M') => {
            let unread_count = app
                .state
                .entries
                .iter()
                .filter(|e| e.read_at.is_none())
                .count();
            if unread_count > 0 {
                app.state.input_mode = InputMode::MarkAllRead { unread_count };
                app.state.input_buffer.clear();
            }
        }
        KeyCode::Char('x')
            // Clear read entries from the visible list (without reloading from DB)
            if app.state.focus == Focus::Entries && app.state.unread_only =>
        {
            app.state.entries.retain(|e| e.read_at.is_none());
            app.state.rebuild_entry_index();
            app.state.fixup_entry_selection();
        }
        KeyCode::F(5) => {
            // Full reload of entries from DB (non-merge)
            dispatch_load_entries(app);
        }
        KeyCode::Char('S') => {
            app.state.sort_mode = app.state.sort_mode.next();
            let label = match app.state.sort_mode {
                crate::app::state::SortMode::DateDesc => &app.lang.sort_date_desc,
                crate::app::state::SortMode::DateAsc => &app.lang.sort_date_asc,
                crate::app::state::SortMode::TitleAsc => &app.lang.sort_title_asc,
            };
            let _ = app.dispatch(Action::SetStatus(format!(
                "{}: {}",
                app.lang.sort_label, label
            )));
            dispatch_load_entries(app);
        }
        KeyCode::Char('R') if app.state.focus == Focus::Feeds => {
            if let Some(feed_id) = app.state.selected_feed {
                let _ = app.dispatch(Action::MarkFeedRead(feed_id));
                let timestamp = now_timestamp();
                for entry in &mut app.state.entries {
                    if entry.feed_id == feed_id && entry.read_at.is_none() {
                        entry.read_at = Some(timestamp);
                    }
                }
                let _ = app.dispatch(Action::RefreshUnreadCounts);
                dispatch_load_entries(app);
            }
        }
        KeyCode::Char('B') if app.state.focus == Focus::Feeds => {
            if let Some(feed_id) = app.state.selected_feed {
                let current = app
                    .state
                    .feeds
                    .iter()
                    .find(|f| f.id == feed_id)
                    .map(|f| f.bypass_cache);
                if let Some(current) = current {
                    let bypass = !current;
                    let _ = app.dispatch(Action::SetFeedBypassCache { feed_id, bypass });
                    let status = if bypass {
                        app.lang.bypass_cache_enabled.clone()
                    } else {
                        app.lang.bypass_cache_disabled.clone()
                    };
                    let _ = app.dispatch(Action::SetStatus(status));
                }
            } else {
                let _ = app.dispatch(Action::SetStatus(app.lang.no_feed_selected.to_string()));
            }
        }
        KeyCode::Char('A') if app.state.focus == Focus::Feeds => {
            let current = app
                .state
                .selected_feed_ref()
                .map(|f| (f.id, f.archived));
            if let Some((feed_id, archived)) = current {
                let archived = !archived;
                let _ = app.dispatch(Action::SetFeedArchived { feed_id, archived });
                let status = if archived {
                    app.lang.feed_archived.clone()
                } else {
                    app.lang.feed_unarchived.clone()
                };
                let _ = app.dispatch(Action::SetStatus(status));
            } else {
                let _ = app.dispatch(Action::SetStatus(app.lang.no_feed_selected.to_string()));
            }
        }
        KeyCode::Char('n')
            if app.state.focus == Focus::Preview && !app.state.preview_match_lines.is_empty() =>
        {
            let next = match app.state.preview_match_current {
                Some(i) if i + 1 < app.state.preview_match_lines.len() => i + 1,
                _ => 0,
            };
            app.state.preview_match_current = Some(next);
            if let Some(&line) = app.state.preview_match_lines.get(next) {
                app.state.preview_scroll = line as u16;
            }
        }
        KeyCode::Char('N')
            if app.state.focus == Focus::Preview && !app.state.preview_match_lines.is_empty() =>
        {
            let prev = match app.state.preview_match_current {
                Some(0) | None => app.state.preview_match_lines.len() - 1,
                Some(i) => i - 1,
            };
            app.state.preview_match_current = Some(prev);
            if let Some(&line) = app.state.preview_match_lines.get(prev) {
                app.state.preview_scroll = line as u16;
            }
        }
        KeyCode::Char('y') if app.state.focus == Focus::Preview => {
            copy_preview_to_clipboard(app);
        }
        KeyCode::Char('o') => {
            open_selected_link_or_entry(app);
        }
        KeyCode::Char('s') => {
            let mut toggled = false;
            if !app.state.selected_entries.is_empty() {
                let ids: Vec<i64> = app.state.selected_entries.iter().copied().collect();
                let timestamp = now_timestamp();
                let any_unsaved = ids.iter().any(|id| {
                    app.state
                        .entry_position(*id)
                        .map(|i| app.state.entries[i].saved_at.is_none())
                        .unwrap_or(false)
                });
                if any_unsaved {
                    for &id in &ids {
                        if let Some(idx) = app.state.entry_position(id) {
                            if app.state.entries[idx].saved_at.is_none() {
                                app.state.entries[idx].saved_at = Some(timestamp);
                            }
                        }
                    }
                    let _ = app.dispatch(Action::MarkAllSaved(ids));
                } else {
                    for &id in &ids {
                        if let Some(idx) = app.state.entry_position(id) {
                            app.state.entries[idx].saved_at = None;
                        }
                    }
                    let _ = app.dispatch(Action::MarkAllUnsaved(ids));
                }
                app.state.selected_entries.clear();
                toggled = true;
            } else if let Some(entry_id) = app.state.selected_entry {
                if let Some(idx) = app.state.entry_position(entry_id) {
                    if app.state.entries[idx].saved_at.is_some() {
                        app.state.entries[idx].saved_at = None;
                        let _ = app.dispatch(Action::MarkUnsaved(entry_id));
                    } else {
                        app.state.entries[idx].saved_at = Some(now_timestamp());
                        let _ = app.dispatch(Action::MarkSaved(entry_id));
                    }
                }
                toggled = true;
            }
            if toggled {
                let _ = app.dispatch(Action::RefreshUnreadCounts);
                if app.state.saved_only {
                    dispatch_load_entries(app);
                }
            }
        }
        KeyCode::Char('/') => {
            app.state.input_mode = InputMode::PanelSearch;
            app.state.input_buffer.clear();
            app.state.panel_search_focus = Some(app.state.focus);
        }
        KeyCode::Char('a') => {
            app.state.input_mode = InputMode::AddFeed;
            app.state.input_buffer.clear();
            let _ = app.dispatch(Action::SetStatus(app.lang.add_feed_prompt.to_string()));
        }
        KeyCode::Char('c')
            if app
                .state
                .selected_feed_ref()
                .is_some_and(|f| f.archived) =>
        {
            let _ = app.dispatch(Action::SetStatus(
                app.lang.archived_feed_cannot_be_grouped.clone(),
            ));
        }
        KeyCode::Char('c') if app.state.selected_feed.is_some() => {
            app.state.input_mode = InputMode::AssignGroup;
            app.state.input_buffer.clear();
            let _ = app.dispatch(Action::SetStatus(app.lang.assign_group_prompt.to_string()));
        }
        KeyCode::Char('C') => {
            app.state.input_mode = InputMode::ManageGroups;
            app.state.input_buffer.clear();
            let _ = app.dispatch(Action::SetStatus(app.lang.group_manage_hint.to_string()));
        }
        KeyCode::Char('i') => {
            if app.state.selected_feed.is_some() {
                app.state.input_mode = InputMode::FeedInfo;
            } else {
                let _ = app.dispatch(Action::SetStatus(app.lang.no_feed_selected.to_string()));
            }
        }
        KeyCode::Char('e') => {
            if let Some(feed_id) = app.state.selected_feed {
                if let Some(feed) = app.state.feeds.iter().find(|f| f.id == feed_id) {
                    app.state.input_mode = InputMode::RenameFeed;
                    app.state
                        .input_buffer
                        .set(feed.custom_title.as_deref().unwrap_or_default());
                }
            } else {
                let _ = app.dispatch(Action::SetStatus(app.lang.no_feed_selected.to_string()));
            }
        }
        KeyCode::Char('d') => {
            if app.state.selected_feed.is_some() {
                app.state.input_mode = InputMode::DeleteFeed;
                app.state.input_buffer.clear();
                let _ = app.dispatch(Action::SetStatus(app.lang.delete_feed_confirm.to_string()));
            } else {
                let _ = app.dispatch(Action::SetStatus(app.lang.no_feed_selected.to_string()));
            }
        }
        KeyCode::Esc => {
            // Clear the search active on the current panel, if any
            let cleared = match app.state.focus {
                Focus::Feeds if app.state.feed_filter_query.is_some() => {
                    app.state.feed_filter_query = None;
                    app.state.rebuild_feed_rows();
                    true
                }
                Focus::Entries if app.state.search_query.is_some() => {
                    let _ = app.dispatch(Action::SetSearchQuery(String::new()));
                    true
                }
                Focus::Preview if app.state.preview_search_query.is_some() => {
                    app.state.preview_search_query = None;
                    app.state.preview_match_lines.clear();
                    app.state.preview_match_current = None;
                    true
                }
                _ => false,
            };
            if !cleared {
                match app.state.focus {
                    Focus::Preview => {
                        if app.state.selected_link_index.is_some() {
                            app.state.selected_link_index = None;
                        } else {
                            let _ = app.dispatch(Action::FocusEntries);
                        }
                    }
                    Focus::Entries => {
                        if !app.state.selected_entries.is_empty() {
                            app.state.selected_entries.clear();
                        } else {
                            let _ = app.dispatch(Action::FocusFeeds);
                        }
                    }
                    Focus::Feeds => {
                        let _ = app.dispatch(Action::ClearStatus);
                    }
                }
            }
        }
        _ => {}
    }

    false
}

fn scroll_to_selected_link(state: &mut crate::app::state::AppState) {
    let url = match state
        .selected_link_index
        .and_then(|i| state.preview_links.get(i))
    {
        Some(u) => u.clone(),
        None => return,
    };
    // Find the first link region matching the selected URL
    if let Some(region) = state.preview_link_regions.iter().find(|r| r.url == url) {
        let line = (region.line).min(u16::MAX as usize) as u16;
        let visible_height = state.preview_body_area.height;
        let scroll = state.preview_scroll;
        if line < scroll {
            state.preview_scroll = line;
        } else if line >= scroll + visible_height {
            state.preview_scroll = line.saturating_sub(visible_height / 2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::state::{Focus, InputMode};
    use crate::app::tests::test_app;
    use crate::store::models::{Entry, Feed};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn seed_feed_with_recent_and_old_entries(app: &mut crate::app::App) -> i64 {
        use crate::app::events::DbCommand;
        use crate::store::models::{NewEntry, NewFeed};

        let _ = app.db.send(DbCommand::CreateFeed(NewFeed {
            title: Some("Feed A".to_string()),
            url: "http://a.test/feed.xml".to_string(),
            created_at: 0,
        }));
        let _ = app.dispatch(Action::LoadFeeds);
        let feed_id = app.state.feeds[0].id;

        let now = now_timestamp();
        let entry = |guid: &str, published_at: i64| NewEntry {
            feed_id,
            guid: guid.to_string(),
            title: Some(guid.to_string()),
            url: None,
            author: None,
            published_at: Some(published_at),
            fetched_at: published_at,
            summary: None,
            content: None,
            content_text: None,
            hash: None,
        };
        let _ = app.db.send(DbCommand::UpsertEntries(vec![
            entry("recent", now - 86400),
            entry("old", now - 200 * 86400),
        ]));
        feed_id
    }

    #[test]
    fn toggling_recent_filter_refreshes_unread_counts() {
        let mut app = test_app();
        let feed_id = seed_feed_with_recent_and_old_entries(&mut app);

        let _ = app.dispatch(Action::RefreshUnreadCounts);
        assert!(app.state.recent_only);
        assert_eq!(app.state.total_unread, 1);
        assert_eq!(app.state.unread_counts.get(&feed_id).copied(), Some(1));

        handle_key(&mut app, key(KeyCode::Char('t')));

        assert!(!app.state.recent_only);
        assert_eq!(app.state.total_unread, 2);
        assert_eq!(app.state.unread_counts.get(&feed_id).copied(), Some(2));
    }

    #[test]
    fn q_returns_quit() {
        let mut app = test_app();
        let quit = handle_key(&mut app, key(KeyCode::Char('q')));
        assert!(quit);
    }

    #[test]
    fn question_mark_toggles_help() {
        let mut app = test_app();
        assert!(!app.state.show_help);
        handle_key(&mut app, key(KeyCode::Char('?')));
        assert!(app.state.show_help);
        handle_key(&mut app, key(KeyCode::Char('?')));
        assert!(!app.state.show_help);
    }

    #[test]
    fn slash_enters_search_mode() {
        let mut app = test_app();
        handle_key(&mut app, key(KeyCode::Char('/')));
        assert_eq!(app.state.input_mode, InputMode::PanelSearch);
    }

    #[test]
    fn a_enters_add_feed_mode() {
        let mut app = test_app();
        handle_key(&mut app, key(KeyCode::Char('a')));
        assert_eq!(app.state.input_mode, InputMode::AddFeed);
    }

    #[test]
    fn d_without_feed_shows_error() {
        let mut app = test_app();
        app.state.selected_feed = None;
        handle_key(&mut app, key(KeyCode::Char('d')));
        assert_eq!(app.state.input_mode, InputMode::None);
        let status = app.state.status.as_ref().expect("status should be set");
        assert!(status.message.contains(&app.lang.no_feed_selected));
    }

    #[test]
    fn d_with_feed_enters_delete_mode() {
        let mut app = test_app();
        app.state.selected_feed = Some(1);
        handle_key(&mut app, key(KeyCode::Char('d')));
        assert_eq!(app.state.input_mode, InputMode::DeleteFeed);
    }

    fn app_with_selected_feed() -> (crate::app::App, i64) {
        use crate::app::events::DbCommand;
        use crate::store::models::NewFeed;

        let mut app = test_app();
        let _ = app.db.send(DbCommand::CreateFeed(NewFeed {
            title: Some("Feed A".to_string()),
            url: "http://a.test/feed.xml".to_string(),
            created_at: 0,
        }));
        let _ = app.dispatch(Action::LoadFeeds);
        let feed_id = app.state.feeds[0].id;
        app.state.selected_feed = Some(feed_id);
        app.state.focus = Focus::Feeds;
        (app, feed_id)
    }

    #[test]
    fn shift_a_archives_and_unarchives_selected_feed() {
        let (mut app, feed_id) = app_with_selected_feed();

        handle_key(&mut app, key(KeyCode::Char('A')));
        let feed = app.state.feeds.iter().find(|f| f.id == feed_id).unwrap();
        assert!(feed.archived);
        let status = app.state.status.as_ref().expect("status");
        assert_eq!(status.message, app.lang.feed_archived);

        handle_key(&mut app, key(KeyCode::Char('A')));
        let feed = app.state.feeds.iter().find(|f| f.id == feed_id).unwrap();
        assert!(!feed.archived);
        let status = app.state.status.as_ref().expect("status");
        assert_eq!(status.message, app.lang.feed_unarchived);
    }

    #[test]
    fn shift_a_without_feed_shows_error() {
        let mut app = test_app();
        app.state.selected_feed = None;
        handle_key(&mut app, key(KeyCode::Char('A')));
        let status = app.state.status.as_ref().expect("status");
        assert!(status.message.contains(&app.lang.no_feed_selected));
    }

    #[test]
    fn c_on_archived_feed_is_blocked() {
        let (mut app, feed_id) = app_with_selected_feed();
        let _ = app.dispatch(Action::SetFeedArchived {
            feed_id,
            archived: true,
        });

        handle_key(&mut app, key(KeyCode::Char('c')));
        assert_eq!(app.state.input_mode, InputMode::None);
        let status = app.state.status.as_ref().expect("status");
        assert_eq!(status.message, app.lang.archived_feed_cannot_be_grouped);
    }

    #[test]
    fn space_on_archived_header_toggles_collapse() {
        let (mut app, feed_id) = app_with_selected_feed();
        let _ = app.dispatch(Action::SetFeedArchived {
            feed_id,
            archived: true,
        });
        app.state.flush_feed_rows();
        let header = app
            .state
            .feed_rows
            .iter()
            .position(|r| matches!(r, FeedRow::ArchivedHeader { .. }))
            .expect("archived header");
        app.state.selected_feed_row_index = Some(header);
        assert!(app.state.archived_collapsed);

        handle_key(&mut app, key(KeyCode::Char(' ')));
        assert!(!app.state.archived_collapsed);
        assert_eq!(app.state.feed_rows.len(), header + 2);
    }

    #[test]
    fn esc_from_preview_to_entries() {
        let mut app = test_app();
        app.state.focus = Focus::Preview;
        handle_key(&mut app, key(KeyCode::Esc));
        assert_eq!(app.state.focus, Focus::Entries);
    }

    #[test]
    fn esc_from_entries_to_feeds() {
        let mut app = test_app();
        app.state.focus = Focus::Entries;
        handle_key(&mut app, key(KeyCode::Esc));
        assert_eq!(app.state.focus, Focus::Feeds);
    }

    #[test]
    fn f_toggles_unread_filter() {
        let mut app = test_app();
        let before = app.state.unread_only;
        handle_key(&mut app, key(KeyCode::Char('f')));
        assert_ne!(app.state.unread_only, before);
        handle_key(&mut app, key(KeyCode::Char('f')));
        assert_eq!(app.state.unread_only, before);
    }

    #[test]
    fn b_toggles_saved_filter() {
        let mut app = test_app();
        let before = app.state.saved_only;
        handle_key(&mut app, key(KeyCode::Char('b')));
        assert_ne!(app.state.saved_only, before);
        handle_key(&mut app, key(KeyCode::Char('b')));
        assert_eq!(app.state.saved_only, before);
    }

    #[test]
    fn navigation_up_down() {
        let mut app = test_app();
        app.state.feeds = vec![
            Feed {
                id: 1,
                title: Some("A".to_string()),
                custom_title: None,
                url: "https://a.com".to_string(),
                etag: None,
                last_modified: None,
                last_checked_at: None,
                group_id: None,
                bypass_cache: false,
                archived: false,
            },
            Feed {
                id: 2,
                title: Some("B".to_string()),
                custom_title: None,
                url: "https://b.com".to_string(),
                etag: None,
                last_modified: None,
                last_checked_at: None,
                group_id: None,
                bypass_cache: false,
                archived: false,
            },
        ];
        app.state.rebuild_feed_rows();
        app.state.selected_feed_row_index = Some(0);
        app.state.focus = Focus::Feeds;

        handle_key(&mut app, key(KeyCode::Down));
        assert_eq!(app.state.selected_feed_row_index, Some(1));

        handle_key(&mut app, key(KeyCode::Up));
        assert_eq!(app.state.selected_feed_row_index, Some(0));
    }

    #[test]
    fn g_and_shift_g_jump_to_first_and_last_feed_row() {
        let mut app = test_app();
        app.state.feeds = vec![
            Feed {
                id: 1,
                title: Some("A".to_string()),
                custom_title: None,
                url: "https://a.com".to_string(),
                etag: None,
                last_modified: None,
                last_checked_at: None,
                group_id: None,
                bypass_cache: false,
                archived: false,
            },
            Feed {
                id: 2,
                title: Some("B".to_string()),
                custom_title: None,
                url: "https://b.com".to_string(),
                etag: None,
                last_modified: None,
                last_checked_at: None,
                group_id: None,
                bypass_cache: false,
                archived: false,
            },
        ];
        app.state.rebuild_feed_rows();
        let last_row = app.state.feed_rows.len() - 1;
        app.state.selected_feed_row_index = Some(0);
        app.state.focus = Focus::Feeds;

        handle_key(&mut app, key(KeyCode::Char('G')));
        assert_eq!(app.state.selected_feed_row_index, Some(last_row));

        handle_key(&mut app, key(KeyCode::Char('g')));
        assert_eq!(app.state.selected_feed_row_index, Some(0));

        // Home/End behave the same
        handle_key(&mut app, key(KeyCode::End));
        assert_eq!(app.state.selected_feed_row_index, Some(last_row));
        handle_key(&mut app, key(KeyCode::Home));
        assert_eq!(app.state.selected_feed_row_index, Some(0));
    }

    #[test]
    fn g_and_shift_g_jump_to_first_and_last_entry() {
        let mut app = app_with_entries();

        handle_key(&mut app, key(KeyCode::Char('G')));
        assert_eq!(app.state.selected_entry, Some(12));
        assert_eq!(app.state.selected_entry_index, Some(2));

        handle_key(&mut app, key(KeyCode::Char('g')));
        assert_eq!(app.state.selected_entry, Some(10));
        assert_eq!(app.state.selected_entry_index, Some(0));

        // Home/End behave the same
        handle_key(&mut app, key(KeyCode::End));
        assert_eq!(app.state.selected_entry, Some(12));
        handle_key(&mut app, key(KeyCode::Home));
        assert_eq!(app.state.selected_entry, Some(10));
    }

    #[test]
    fn shift_j_scrolls_preview_down() {
        let mut app = test_app();
        app.state.preview_content_len = 20;
        app.state.preview_scroll = 0;
        handle_key(&mut app, key(KeyCode::Char('J')));
        assert!(app.state.preview_scroll > 0);
    }

    #[test]
    fn shift_k_scrolls_preview_up() {
        let mut app = test_app();
        app.state.preview_content_len = 20;
        app.state.preview_scroll = 10;
        handle_key(&mut app, key(KeyCode::Char('K')));
        assert!(app.state.preview_scroll < 10);
    }

    fn sample_entry(id: i64) -> Entry {
        Entry {
            id,
            feed_id: 1,
            title: Some(format!("Entry {id}")),
            url: None,
            author: None,
            published_at: None,
            fetched_at: 0,
            summary: None,
            content: None,
            read_at: None,
            saved_at: None,
        }
    }

    fn app_with_entries() -> crate::app::App {
        let mut app = test_app();
        app.state.entries = vec![sample_entry(10), sample_entry(11), sample_entry(12)];
        app.state.selected_entry = Some(10);
        app.state.selected_entry_index = Some(0);
        app.state.focus = Focus::Entries;
        app
    }

    #[test]
    fn shift_m_with_unread_entries_asks_for_confirmation() {
        let mut app = app_with_entries();
        handle_key(&mut app, key(KeyCode::Char('M')));
        assert_eq!(
            app.state.input_mode,
            InputMode::MarkAllRead { unread_count: 3 }
        );
        assert!(app.state.entries.iter().all(|e| e.read_at.is_none()));
    }

    #[test]
    fn shift_m_without_unread_entries_does_nothing() {
        let mut app = app_with_entries();
        for entry in &mut app.state.entries {
            entry.read_at = Some(1);
        }
        handle_key(&mut app, key(KeyCode::Char('M')));
        assert_eq!(app.state.input_mode, InputMode::None);
    }

    #[test]
    fn mark_all_visible_read_marks_entries_and_adjusts_counts() {
        let mut app = app_with_entries();
        app.state.entries[1].read_at = Some(1);
        app.state.unread_counts.insert(1, 5);

        mark_all_visible_read(&mut app);

        assert!(app.state.entries.iter().all(|e| e.read_at.is_some()));
        assert_eq!(app.state.unread_counts.get(&1).copied(), Some(3));
    }

    #[test]
    fn space_toggles_entry_selection() {
        let mut app = app_with_entries();
        assert!(app.state.selected_entries.is_empty());

        handle_key(&mut app, key(KeyCode::Char(' ')));
        assert!(app.state.selected_entries.contains(&10));

        // Toggle off
        handle_key(&mut app, key(KeyCode::Char(' ')));
        assert!(!app.state.selected_entries.contains(&10));
    }

    #[test]
    fn space_selects_multiple_entries() {
        let mut app = app_with_entries();

        // Select first entry
        handle_key(&mut app, key(KeyCode::Char(' ')));
        assert!(app.state.selected_entries.contains(&10));

        // Move down and select second
        handle_key(&mut app, key(KeyCode::Down));
        handle_key(&mut app, key(KeyCode::Char(' ')));
        assert!(app.state.selected_entries.contains(&10));
        assert!(app.state.selected_entries.contains(&11));
        assert_eq!(app.state.selected_entries.len(), 2);
    }

    #[test]
    fn esc_clears_selection_before_changing_focus() {
        let mut app = app_with_entries();

        handle_key(&mut app, key(KeyCode::Char(' ')));
        assert!(!app.state.selected_entries.is_empty());

        // First Esc clears selection, stays in Entries
        handle_key(&mut app, key(KeyCode::Esc));
        assert!(app.state.selected_entries.is_empty());
        assert_eq!(app.state.focus, Focus::Entries);

        // Second Esc goes to Feeds
        handle_key(&mut app, key(KeyCode::Esc));
        assert_eq!(app.state.focus, Focus::Feeds);
    }

    #[test]
    fn i_with_feed_enters_feed_info_mode() {
        let mut app = test_app();
        app.state.selected_feed = Some(1);
        handle_key(&mut app, key(KeyCode::Char('i')));
        assert_eq!(app.state.input_mode, InputMode::FeedInfo);
    }

    #[test]
    fn i_without_feed_shows_error() {
        let mut app = test_app();
        app.state.selected_feed = None;
        handle_key(&mut app, key(KeyCode::Char('i')));
        assert_eq!(app.state.input_mode, InputMode::None);
        let status = app.state.status.as_ref().expect("status should be set");
        assert!(status.message.contains(&app.lang.no_feed_selected));
    }

    #[test]
    fn entries_loaded_clears_selection() {
        let mut app = app_with_entries();
        app.state.selected_entries.insert(10);
        app.state.selected_entries.insert(11);

        app.state
            .reduce(Action::EntriesLoaded(vec![sample_entry(20)]));
        assert!(app.state.selected_entries.is_empty());
    }

    #[test]
    fn slash_sets_panel_search_focus_to_current_panel() {
        let mut app = test_app();
        app.state.focus = Focus::Feeds;
        handle_key(&mut app, key(KeyCode::Char('/')));
        assert_eq!(app.state.input_mode, InputMode::PanelSearch);
        assert_eq!(app.state.panel_search_focus, Some(Focus::Feeds));

        app.state.input_mode = InputMode::None;
        app.state.focus = Focus::Entries;
        handle_key(&mut app, key(KeyCode::Char('/')));
        assert_eq!(app.state.panel_search_focus, Some(Focus::Entries));

        app.state.input_mode = InputMode::None;
        app.state.focus = Focus::Preview;
        handle_key(&mut app, key(KeyCode::Char('/')));
        assert_eq!(app.state.panel_search_focus, Some(Focus::Preview));
    }

    #[test]
    fn slash_clears_input_buffer() {
        let mut app = test_app();
        app.state.input_buffer.set("old query");
        handle_key(&mut app, key(KeyCode::Char('/')));
        assert!(app.state.input_buffer.is_empty());
    }

    #[test]
    fn n_navigates_preview_matches_forward() {
        let mut app = test_app();
        app.state.focus = Focus::Preview;
        app.state.preview_match_lines = vec![5, 15, 25];
        app.state.preview_match_current = None;

        handle_key(&mut app, key(KeyCode::Char('n')));
        assert_eq!(app.state.preview_match_current, Some(0));
        assert_eq!(app.state.preview_scroll, 5);

        handle_key(&mut app, key(KeyCode::Char('n')));
        assert_eq!(app.state.preview_match_current, Some(1));
        assert_eq!(app.state.preview_scroll, 15);

        handle_key(&mut app, key(KeyCode::Char('n')));
        assert_eq!(app.state.preview_match_current, Some(2));
        assert_eq!(app.state.preview_scroll, 25);

        // Wraps around
        handle_key(&mut app, key(KeyCode::Char('n')));
        assert_eq!(app.state.preview_match_current, Some(0));
        assert_eq!(app.state.preview_scroll, 5);
    }

    #[test]
    fn n_reverse_navigates_preview_matches() {
        let mut app = test_app();
        app.state.focus = Focus::Preview;
        app.state.preview_match_lines = vec![5, 15, 25];
        app.state.preview_match_current = None;

        // N from None goes to last match
        handle_key(&mut app, key(KeyCode::Char('N')));
        assert_eq!(app.state.preview_match_current, Some(2));
        assert_eq!(app.state.preview_scroll, 25);

        handle_key(&mut app, key(KeyCode::Char('N')));
        assert_eq!(app.state.preview_match_current, Some(1));
        assert_eq!(app.state.preview_scroll, 15);
    }

    #[test]
    fn n_noop_without_matches() {
        let mut app = test_app();
        app.state.focus = Focus::Preview;
        app.state.preview_match_lines = vec![];
        handle_key(&mut app, key(KeyCode::Char('n')));
        assert_eq!(app.state.preview_match_current, None);
    }

    #[test]
    fn n_noop_outside_preview() {
        let mut app = test_app();
        app.state.focus = Focus::Entries;
        app.state.preview_match_lines = vec![5, 15];
        handle_key(&mut app, key(KeyCode::Char('n')));
        assert_eq!(app.state.preview_match_current, None);
    }

    #[test]
    fn esc_clears_feed_filter_search() {
        let mut app = test_app();
        app.state.feed_filter_query = Some("rust".to_string());
        app.state.focus = Focus::Feeds;
        handle_key(&mut app, key(KeyCode::Esc));
        assert!(app.state.feed_filter_query.is_none());
    }

    #[test]
    fn esc_clears_preview_search() {
        let mut app = test_app();
        app.state.preview_search_query = Some("test".to_string());
        app.state.preview_match_lines = vec![1, 5, 10];
        app.state.preview_match_current = Some(1);
        app.state.focus = Focus::Preview;
        handle_key(&mut app, key(KeyCode::Esc));
        assert!(app.state.preview_search_query.is_none());
        assert!(app.state.preview_match_lines.is_empty());
        assert!(app.state.preview_match_current.is_none());
    }

    #[test]
    fn esc_only_clears_search_of_current_panel() {
        let mut app = test_app();
        app.state.feed_filter_query = Some("query".to_string());
        app.state.preview_search_query = Some("test".to_string());
        app.state.focus = Focus::Preview;
        // Esc on Preview clears preview search only, not feed filter
        handle_key(&mut app, key(KeyCode::Esc));
        assert!(app.state.preview_search_query.is_none());
        assert_eq!(app.state.feed_filter_query.as_deref(), Some("query"));
        assert_eq!(app.state.focus, Focus::Preview); // still on Preview
    }

    #[test]
    fn esc_navigates_when_no_search_active_on_panel() {
        let mut app = test_app();
        // Feed filter active but we're on Preview with no preview search
        app.state.feed_filter_query = Some("query".to_string());
        app.state.focus = Focus::Preview;
        app.state.preview_search_query = None;
        handle_key(&mut app, key(KeyCode::Esc));
        // No preview search to clear → navigates back to Entries
        assert_eq!(app.state.focus, Focus::Entries);
        // Feed filter stays untouched
        assert_eq!(app.state.feed_filter_query.as_deref(), Some("query"));
    }

    #[test]
    fn y_outside_preview_is_noop() {
        let mut app = test_app();
        app.state.focus = Focus::Feeds;
        handle_key(&mut app, key(KeyCode::Char('y')));
        assert!(app.state.status.is_none());

        app.state.focus = Focus::Entries;
        handle_key(&mut app, key(KeyCode::Char('y')));
        assert!(app.state.status.is_none());
    }

    #[test]
    fn y_preview_no_entry_shows_error() {
        let mut app = test_app();
        app.state.focus = Focus::Preview;
        app.state.selected_entry = None;
        handle_key(&mut app, key(KeyCode::Char('y')));
        let status = app.state.status.as_ref().expect("status should be set");
        assert!(status.message.contains(&app.lang.no_entry_selected));
    }

    #[test]
    fn y_preview_with_entry_sets_status() {
        let mut app = test_app();
        let mut entry = sample_entry(10);
        entry.content = Some("<p>Hello world</p>".to_string());
        app.state.reduce(Action::EntriesLoaded(vec![entry]));
        app.state.focus = Focus::Preview;
        handle_key(&mut app, key(KeyCode::Char('y')));
        let status = app.state.status.as_ref().expect("status should be set");
        // Either copied or failed (clipboard may not be available in all environments)
        let msg = &status.message;
        assert!(
            msg.contains(&app.lang.copied_to_clipboard) || msg.contains(&app.lang.copy_failed),
            "unexpected status: {msg}"
        );
    }

    #[test]
    fn x_clears_read_entries_when_unread_only() {
        let mut app = test_app();
        let mut e1 = sample_entry(10);
        e1.read_at = Some(1000); // read
        let e2 = sample_entry(11); // unread
        let mut e3 = sample_entry(12);
        e3.read_at = Some(2000); // read
        app.state.entries = vec![e1, e2, e3];
        app.state.selected_entry = Some(10);
        app.state.selected_entry_index = Some(0);
        app.state.rebuild_entry_index();
        app.state.unread_only = true;
        app.state.focus = Focus::Entries;

        handle_key(&mut app, key(KeyCode::Char('x')));

        assert_eq!(app.state.entries.len(), 1);
        assert_eq!(app.state.entries[0].id, 11);
        assert_eq!(app.state.selected_entry, Some(11));
    }

    #[test]
    fn x_noop_when_not_unread_only() {
        let mut app = test_app();
        let mut e1 = sample_entry(10);
        e1.read_at = Some(1000);
        let e2 = sample_entry(11);
        app.state.entries = vec![e1, e2];
        app.state.rebuild_entry_index();
        app.state.unread_only = false;

        handle_key(&mut app, key(KeyCode::Char('x')));

        // Nothing removed since unread_only is false
        assert_eq!(app.state.entries.len(), 2);
    }
}

fn copy_preview_to_clipboard(app: &mut App) {
    let entry = app
        .state
        .selected_entry
        .and_then(|id| app.state.entry_position(id))
        .and_then(|i| app.state.entries.get(i));
    let entry = match entry {
        Some(e) => e,
        None => {
            let _ = app.dispatch(Action::SetStatus(app.lang.no_entry_selected.to_string()));
            return;
        }
    };
    let title = entry.title.as_deref().unwrap_or("");
    let html = entry
        .content
        .as_deref()
        .or(entry.summary.as_deref())
        .unwrap_or("");
    let body = html2text::config::plain_no_decorate()
        .string_from_read(html.as_bytes(), 10_000)
        .unwrap_or_default();
    let text = if title.is_empty() {
        body
    } else {
        format!("{title}\n\n{body}")
    };
    match arboard::Clipboard::new().and_then(|mut cb| cb.set_text(&text)) {
        Ok(()) => {
            let _ = app.dispatch(Action::SetStatus(app.lang.copied_to_clipboard.to_string()));
        }
        Err(e) => {
            let _ = app.dispatch(Action::SetStatus(format!("{}: {e}", app.lang.copy_failed)));
        }
    }
}

fn open_selected_link_or_entry(app: &mut App) {
    let link_url = app
        .state
        .selected_link_index
        .and_then(|i| app.state.preview_links.get(i).cloned());
    if let Some(url) = link_url {
        match open_url(&url) {
            Ok(()) => {
                let _ = app.dispatch(Action::SetStatus(app.lang.opened_in_browser.to_string()));
            }
            Err(error) => {
                let _ = app.dispatch(Action::DbError(error));
            }
        }
    } else if let Some(entry_id) = app.state.selected_entry {
        if let Some(entry) = app
            .state
            .entry_position(entry_id)
            .and_then(|i| app.state.entries.get(i))
        {
            if let Some(url) = entry.url.as_deref().filter(|v| !v.trim().is_empty()) {
                match open_url(url) {
                    Ok(()) => {
                        let _ =
                            app.dispatch(Action::SetStatus(app.lang.opened_in_browser.to_string()));
                    }
                    Err(error) => {
                        let _ = app.dispatch(Action::DbError(error));
                    }
                }
            } else {
                let _ = app.dispatch(Action::SetStatus(app.lang.entry_has_no_url.to_string()));
            }
        }
    } else {
        let _ = app.dispatch(Action::SetStatus(app.lang.no_entry_selected.to_string()));
    }
}
