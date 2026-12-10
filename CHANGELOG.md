# Changelog

## [Unreleased]

### Added

- **Archive feeds**: Press `A` in the Feeds panel to archive a feed that no longer works (e.g. a blog that has closed). Archived feeds are skipped by every refresh (`r`, per-category refresh and the automatic interval) and are listed in a virtual *Archived* section at the end of the Feeds panel, collapsed by default (`Space` expands it). Their entries are kept and can still be read: selecting the *Archived* header shows the entries of all archived feeds. Archiving does not touch the feed's category, so unarchiving returns it to where it was. An archived feed cannot be assigned to a category (`c`) until it is unarchived

### Internal

- Schema migration v6: `feeds.archived` column (`INTEGER NOT NULL DEFAULT 0`)
- `Feed.archived`; `Repo::set_feed_archived`, `Repo::archived_entries_filtered`, `Repo::count_archived_entries`; category and uncategorized entry queries and counts exclude archived feeds
- `FeedRow::ArchivedHeader`, `AppState::archived_collapsed`; `Action::SetFeedArchived`, `Action::LoadArchivedEntries`, `Action::ToggleArchivedCollapse`; `DbCommand::SetFeedArchived`, `DbCommand::ArchivedEntriesFiltered`, `DbCommand::CountArchivedEntries`
- New i18n strings (`archived_section`, `feed_archived`, `feed_unarchived`, `archived_feed_cannot_be_grouped`, `help_toggle_archive`) in English and Catalan

## [1.6.1] - 2026-09-24

### Fixed

- **Text inputs could only be edited at the end**: The cursor was always at the end of the value, so fixing a typo in the middle of a feed URL meant erasing it entirely. All text inputs (add feed, rename feed, edit feed URL, category name and the `/` search bar) now support `←`/`→`, `Home`/`End`, `Delete` and `Backspace` at the cursor position, which is shown highlighted
- **HTTP errors hid their real cause**: Only the outermost error was logged, so a body download timeout appeared as `error decoding response body`. The log and status bar now show the full cause chain (e.g. `error decoding response body: request or response body error: operation timed out`)
- **Oversized feeds timed out mid-download**: Some feeds (e.g. a Blogger feed losing its `max-results` parameter on an `http` → `https` redirect) served tens of megabytes and failed every refresh with a confusing timeout. Downloads are now capped by the new `max_feed_size_mb` option in `config.toml` (default 10) and fail with `Feed exceeds the size limit of 10 MB`

## [1.6.0] - 2026-09-21

### Added

- **Edit a feed's URL**: Press `u` in the Feed info modal (`i`) to change the feed's URL in place. Entries and read state are kept; the feed's `ETag` / `Last-Modified` are cleared so the next refresh fetches the new URL unconditionally. Invalid URLs and URLs already used by another feed are rejected with an error and the editor stays open
- **Confirmation before marking all as read**: `M` now opens a confirm modal showing how many visible entries would be marked, instead of marking them immediately. `y`/`s` confirms; `n`, `Esc` or `Enter` cancels
- **Configurable fetch timeout**: New `fetch_timeout_seconds` option in `config.toml` (default 30, previously a fixed 10). Large feeds (e.g. Blogger feeds embedding base64 images) could not download in time and failed every refresh

### Fixed

- **Fetch errors logged as just `Fetch`**: `SchedulerError` discarded the underlying error, so the log and status bar could not tell a timeout from a 404. The message is now preserved (e.g. `HTTP error: operation timed out`, `HTTP status 404`)

### Internal

- `SchedulerError::Fetch(String)` carries the `FetchError` text and implements `Display`
- `Config::fetch_timeout()`; `App::new` takes `FetchOptions` instead of building the default client itself
- `Repo::set_feed_url`; `Action::SetFeedUrl` / `DbCommand::SetFeedUrl`; `InputMode::EditFeedUrl` and `InputMode::MarkAllRead { unread_count }`
- `AppState::selected_feed_ref` replaces the repeated `selected_feed` → `feeds.iter().find` lookup
- The mark-all-read logic moved from the `M` key handler to `mark_all_visible_read`, which no longer depends on the entry index
- New i18n strings (`feed_url_updated`, `feed_info_hint`, `edit_feed_url_title`, `mark_all_read_title`, `mark_all_read_confirm`) in English and Catalan
- New tests: `set_feed_url_updates_url_and_clears_cache_state`, `set_feed_url_rejects_duplicate_url`, `set_feed_url_rejects_invalid_url`, `set_feed_url_updates_feed_in_state`, `set_feed_url_duplicate_keeps_db_error_status`, `feed_info_u_opens_url_editor_prefilled`, `feed_info_u_without_feed_does_nothing`, `edit_feed_url_esc_returns_to_feed_info`, `edit_feed_url_typing_edits_buffer`, `edit_feed_url_enter_with_invalid_url_shows_error_and_stays_open`, `edit_feed_url_enter_unchanged_returns_to_feed_info`, `edit_feed_url_modal_shows_input_with_url`, `shift_m_with_unread_entries_asks_for_confirmation`, `shift_m_without_unread_entries_does_nothing`, `mark_all_visible_read_marks_entries_and_adjusts_counts`, `mark_all_read_y_confirms_and_marks_entries`, `mark_all_read_s_confirms_catalan`, `mark_all_read_n_cancels`, `mark_all_read_esc_cancels`, `mark_all_read_enter_cancels`, `mark_all_read_modal_shows_count`, `scheduler_error_keeps_fetch_error_message`, `fetch_timeout_defaults_to_thirty_seconds`, `parse_fetch_timeout_seconds`, `fetch_timeout_zero_falls_back_to_default`

## [1.5.1] - 2026-08-07

### Fixed

- **Unread counters not recalculated when toggling the time filter (`t`)**: The counters kept the cutoff from before the toggle, so showing older entries listed them all while the feed, group and total counters still only counted the recent-days window
- **Aggregate unread counters ignored the feeds filter (`/`)**: Group headers, the uncategorized header and the "All feeds" row counted feeds hidden by the filter, so a header's number did not match the feeds listed under it
- **Groups with no matching feeds stayed visible when filtering (`/`)**: Their headers remained, showing a count for feeds that had all been filtered out

### Internal

- The `t` handler dispatches `RefreshUnreadCounts` so the counters and the entries list always share the same `since` cutoff
- `AppState::unread_by_group` centralises the per-group unread totals (previously computed in three places, none of which applied the feeds filter) and `AppState::feed_matches_filter` is shared between row filtering and counting so they cannot diverge; `AppState::all_feeds_unread` backs the "All feeds" row. The status bar total stays global
- Header visibility now depends on whether a group has any visible feed rather than on its unread count being zero, which also covers the previous `hide_read_feeds` behavior
- New tests: `toggling_recent_filter_refreshes_unread_counts`, `group_header_count_matches_visible_feeds_when_filtering`, `ungrouped_header_count_matches_visible_feeds_when_filtering`, `all_feeds_unread_respects_feed_filter`, `adjust_unread_count_keeps_group_header_filtered`, `filtering_hides_groups_without_matching_feeds`, `filtering_hides_ungrouped_header_without_matching_feeds`, `filtering_keeps_collapsed_group_with_matching_feed`, `empty_group_stays_visible_without_filter`

## [1.5.0] - 2026-07-07

### Added

- **Per-feed cache bypass**: Toggle with `B` in the Feeds panel to mark a feed whose fetches should skip intermediary caches. Some servers (e.g. WordPress behind a misconfigured Nginx reverse-proxy cache) serve stale content to cookieless clients while returning `x-cache-status: UPDATING`, so the feed appears frozen days behind. Marked feeds send a bypass cookie that forces the origin to return fresh content. Off by default, so all other feeds keep using conditional GET (`ETag` / `If-Modified-Since`) and stay cache-friendly. The Feed info modal (`i`) shows whether bypass is enabled

### Internal

- Schema migration v5: `feeds.bypass_cache` column (`INTEGER NOT NULL DEFAULT 0`)
- `Feed.bypass_cache` field; `Repo::set_feed_bypass_cache`; `FetchJob.bypass_cache` gates the bypass cookie in the scheduler
- `Action::SetFeedBypassCache` / `DbCommand::SetFeedBypassCache`; new i18n strings (`bypass_cache_enabled`, `bypass_cache_disabled`, `help_toggle_bypass`) in English and Catalan
- New test: `set_feed_bypass_cache_persists`

> **Downgrade note**: Running this version migrates the database to schema v5. Earlier versions (≤ 1.4.1) only support schema v4 and will refuse to start against a v5 database with `Database schema v5 is newer than supported v4`. The migration is additive and non-destructive (a single new column with a default), so to roll back you can remove the v5 marker with `DELETE FROM schema_version WHERE version = 5;` on the database file before launching the older version. See [Database & version compatibility](README.md#database--version-compatibility).

## [1.4.1] - 2026-06-03

### Fixed

- **Mouse clicks on scrolled lists select the wrong item**: When the Feeds or Entries list was scrolled (or navigated to the bottom), clicking a row selected the item at that screen position as if the list were not scrolled, instead of the visible item under the cursor
- **Mouse wheel does not scroll the Feeds list**: The scroll-wheel handler only acted on the Entries and Preview panels; scrolling over the Feeds panel now moves the feed selection and loads its entries, matching keyboard navigation

### Internal

- `AppState` persists the rendered scroll offset of the Feeds and Entries lists (`feeds_list_offset`, `entries_list_offset`); mouse hit-testing adds this offset when mapping a screen row to a list index
- New test: `list_index_accounts_for_scroll_offset`

## [1.4.0] - 2026-04-30

### Added

- **Top/bottom navigation in lists**: `g` / `Home` jumps to the first item and `G` / `End` jumps to the last item in the Feeds and Entries panels. Previously these keys only worked in the Preview panel
- **Vim-style scroll in help modal**: `g` / `G` jump to top/bottom and `J` / `K` page up/down, alongside the existing `j` / `k` / `Home` / `End` / `PgUp` / `PgDn`

### Changed

- **Saved filter moved from `g` to `b`** ⚠️: To free up `g` for top-of-list navigation, the keybinding to toggle the saved filter is now `b` (mnemonic for "bookmark"). Existing users will need to update their muscle memory
- Help modal column widened to keep keys and labels visually separated when key text is long (e.g. `Home/End g/G`)

### Internal

- `Action::ScrollTop` / `ScrollBottom` reducers extended to handle `Focus::Feeds` and `Focus::Entries` (selecting first/last row), in addition to the existing Preview behavior
- New tests: `b_toggles_saved_filter`, `g_and_shift_g_jump_to_first_and_last_feed_row`, `g_and_shift_g_jump_to_first_and_last_entry`, `help_g_and_shift_g_jump_to_top_and_bottom`, `help_shift_j_and_k_page_scroll`

## [1.3.1] - 2026-04-02

### Fixed

- **Save no longer clears read entries**: Pressing `s` to save/unsave entries while the unread filter was active would reload entries from the database, removing read entries from the visible list

### Internal

- Deduplicated save-toggle logic: `RefreshUnreadCounts` and `dispatch_load_entries` are now called once after the save branch instead of in each arm

## [1.3.0] - 2026-03-16

### Added

- **Copy preview to clipboard**: Press `y` in the Preview panel to copy the rendered text (title + body) to the system clipboard
- **Clear read entries**: Press `x` in the Entries panel (when unread filter is active) to remove already-read entries from the visible list
- **Reload entries**: Press `F5` to force a full reload of entries from the database
- **Mouse scroll in help modal**: Scroll up/down with the mouse wheel while the help dialog is open

### Changed

- **Merge-based refresh**: After a background refresh, new entries are merged into the current list instead of replacing it, preserving read entries and scroll position
- **Help scroll clamping**: Help modal scroll is now bounded to the actual content height instead of allowing unbounded scrolling
- New dependency: `arboard` for cross-platform clipboard support

### Internal

- New `Action::EntriesMerged` for merge-based entry loading
- Extracted `fixup_entry_selection()` and `resort_entries()` from reducers to reduce duplication
- `handle_help_scroll()` shared between keyboard and mouse input
- `help_max_scroll` field in `AppState` computed during render
- New i18n keys: `copied_to_clipboard`, `copy_failed`, `help_copy_preview`, `help_clear_read`, `help_reload_entries` (en + ca)
- New tests: clipboard copy, clear read entries, merge entries, resort, help scroll clamping, help mouse scroll

## [1.2.0] - 2026-03-11

### Added

- **Context-aware panel search**: `/` now searches differently depending on the focused panel:
  - **Feeds**: Filter feeds by name in real-time (case-insensitive)
  - **Entries**: Full-text search against the database
  - **Preview**: Highlight matching text with `n`/`N` navigation between matches
- **Refresh selected feed from entries**: Press `r` in the Entries panel to refresh only the current feed
- **Inline search bar**: Search input is now rendered at the bottom of each panel instead of a modal dialog
- **Match counter in preview**: Shows current/total matches (e.g. `[2/5]`) during preview search

### Changed

- `Esc` behavior is now layered: first clears the active search on the current panel, then navigates back
- Search is automatically cleared when switching feeds
- Help modal updated with `n`/`N` keybinding for next/previous match
- **Status bar layout**: Refreshing spinner and notifications now appear before the unread count on the right side, with consistent separators

### Internal

- `InputMode::Search` replaced by `InputMode::PanelSearch` with `panel_search_focus` tracking which panel initiated the search
- New state fields: `feed_filter_query`, `preview_search_query`, `preview_match_lines`, `preview_match_current`
- `adjust_unread_count` optimises read/unread toggling by updating counters locally instead of dispatching `RefreshUnreadCounts` to the database
- `highlight_spans` utility handles case-insensitive matching with correct multi-byte Unicode offset mapping
- `element_link_url` extracted as shared helper, removing duplication between `extract_links` and `convert_line`
- Removed unused i18n keys: `search_prompt`, `search_title`, `query_label`
- New tests covering panel search, match navigation, Esc layering, highlight spans, and unread count adjustment

## [1.1.0] - 2026-03-10

### Added

- **Feed selection and visibility toggle**: Select/deselect entries with `Space` in the entries panel, with checkbox indicators
- **Batch operations on selected entries**: Mark read/unread (`m`) and save/unsave (`s`) multiple selected entries at once
- **Hide read feeds**: Toggle with `.` to hide feeds with no unread entries; groups with no unread feeds are also hidden. Preference is persisted in config
- **Feed info modal**: Press `i` to show feed title and URL in a modal dialog
- **Auto-scroll to selected link**: Tab/Shift+Tab link navigation now scrolls the preview to keep the selected link visible

### Changed

- Default theme set to `terminal`
- Increased fetch concurrency for faster feed refresh
- `Esc` in entries panel now clears selection before switching focus to feeds
- `flush_feed_rows` returns whether the selected feed changed, allowing automatic entry reload

### Fixed

- Preview link navigation (`Tab`/`Shift+Tab`) now scrolls to keep the selected link visible

### Internal

- New DB commands: `MarkAllUnread`, `MarkAllSaved`, `MarkAllUnsaved` with corresponding repo methods
- `AppState` tracks `selected_entries: HashSet<i64>` and `hide_read_feeds: bool`
- `rebuild_feed_rows` respects `hide_read_feeds` filter, hiding empty feeds and groups
- `update_feed_row_counts` optimises unread counter updates without full row rebuild
- New `InputMode::FeedInfo` variant and `Modal::FeedInfo` for the feed info dialog
- Added i18n keys for feed info, hide/show read feeds, and select entry help text (en + ca)
- Theme support for `selected_entry` style across all theme files
- New tests: `hide_read_feeds_filters_rows`, `hide_read_feeds_hides_empty_groups`, `feed_info_esc_closes`, `feed_info_ignores_other_keys`

## [1.0.1] - 2026-03-09

### Added

- **Simple theme**: New minimal theme option

### Changed

- Package name changed to `rivulet-reader`

### Fixed

- Remove unknown name on Linux release workflow

## [1.0.0] - 2026-03-09

### Added

- **3-panel TUI layout**: Feeds, Entries, and Preview panels with keyboard and mouse navigation
- **Feed management**: Add, rename, and delete RSS/Atom feeds
- **Feed auto-discovery**: Automatically detect feed URLs from website URLs
- **Feed categories/groups**: Organize feeds by topic with collapsible sections
- **OPML import/export**: Import and export feed subscriptions in OPML format
- **Rich preview**: HTML-to-text rendering with bold, italic, links, and code styles
- **Incremental search**: Real-time filtering while typing
- **Entry filters**: Filter by unread, saved, and time period
- **Sort modes**: Multiple sort options for entries
- **Entry management**: Mark read/unread, save/unsave, mark all read, mark feed read
- **Open in browser**: Open entries and links in the default browser
- **Resizable panels**: `H`/`L` keys to grow/shrink the focused panel
- **Toggle layout**: Switch between different panel layout configurations
- **Mouse support**: Click to select feeds/entries, scroll preview
- **Refresh animation**: Braille spinner in status bar during feed refresh
- **Entry counter**: "ENTRIES (12/45)" showing filtered/total count
- **Help modal**: Two-column help with sections (Navigation/Feeds/Entries/General)
- **Theming system**: Customizable themes via TOML files (catppuccin-mocha, catppuccin-latte, gruvbox, gruvbox-light, kanagawa, solarized-light)
- **Internationalization (i18n)**: English and Catalan support via TOML locale files
- **Configuration**: `~/.config/rivulet/config.toml` for language, refresh interval, theme, and layout
- **SQLite storage**: Local database with robust migrations
- **Background scheduler**: Automatic feed refresh at configurable intervals
- **Release workflow**: GitHub Actions CI/CD, Homebrew formula, and AUR package
- **License**: GNU GPL v3
