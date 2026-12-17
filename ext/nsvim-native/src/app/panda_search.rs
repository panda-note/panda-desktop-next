//! Merges local Markdown matches with the server's full-text results.

use std::{
    collections::HashSet,
    sync::{Arc, atomic::{AtomicU64, Ordering}},
    thread,
    time::Duration,
};

use super::{CONNECT_GENERATION, MemoPage, MemoRecord, PandaState, cache, client, encode_query, runtime};
use crate::{app::App, bridge};

#[derive(Default)]
struct Scope {
    notebook: Option<String>,
    tag: Option<String>,
    trash: bool,
    pinned: bool,
    archived: bool,
}

#[derive(Default)]
pub(crate) struct GlobalSearch {
    pub query: String,
    pub results: Vec<MemoRecord>,
    /// Tasks whose title or note matches the query, shown beside the note hits.
    pub todos: Vec<super::TodoRecord>,
    pub loading: bool,
    pub local_only: bool,
    token: Arc<AtomicU64>,
}

impl GlobalSearch {
    pub(super) fn clear(&mut self) {
        self.token.fetch_add(1, Ordering::Relaxed);
        self.query.clear();
        self.results.clear();
        self.todos.clear();
        self.loading = false;
        self.local_only = false;
    }
}

#[derive(Clone, Copy)]
enum SearchTarget {
    List(u64),
    Global(u64),
}

impl SearchTarget {
    fn is_global(self) -> bool {
        matches!(self, Self::Global(_))
    }

    fn publish(self, state: &mut PandaState, mut rows: Vec<MemoRecord>, loading: bool, outcome: Option<Result<(), String>>) {
        match self {
            Self::List(expected) if state.list_generation == expected => {
                state.memos = rows;
                state.loading = loading;
                if let Some(outcome) = outcome {
                    state.status = outcome.err().map_or_else(|| "Connected".into(), |error| format!("Showing local results · {error}"));
                }
            }
            Self::Global(expected) if state.global_search.token.load(Ordering::Relaxed) == expected => {
                rows.truncate(200);
                state.global_search.results = rows;
                state.global_search.loading = loading;
                if let Some(result) = outcome {
                    state.global_search.local_only = result.is_err();
                }
            }
            _ => {}
        }
    }

    /// Publish the task hits for a global query. List searches keep their task list untouched.
    fn publish_todos(self, state: &mut PandaState, mut todos: Vec<super::TodoRecord>) {
        if let Self::Global(expected) = self
            && state.global_search.token.load(Ordering::Relaxed) == expected
        {
            todos.truncate(50);
            state.global_search.todos = todos;
        }
    }
}

impl Scope {
    fn new(state: &PandaState) -> Self {
        Self { notebook: state.selected_notebook.clone(), tag: state.selected_tag.clone(), trash: state.trash,
            pinned: state.pinned_only, archived: state.archived_only }
    }

    fn includes(&self, row: &MemoRecord) -> bool {
        row.is_deleted == self.trash
            && self.notebook.as_ref().is_none_or(|id| id == &row.notebook_id)
            && self.tag.as_ref().is_none_or(|tag| row.tags.iter().any(|item| item.eq_ignore_ascii_case(tag)))
            && (!self.pinned || row.is_pinned)
            && (!self.archived || row.is_archived)
    }
}

/// Case-insensitive substring test with no allocation for ASCII text. `needle` must already be
/// folded to lowercase (the search query is folded once, before matching). Non-ASCII text still
/// folds through `to_lowercase`, so CJK and accented queries keep the same semantics.
fn contains_folded(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    if haystack.is_ascii() {
        let bytes = needle.as_bytes();
        return haystack.as_bytes().windows(bytes.len()).any(|window| window.eq_ignore_ascii_case(bytes));
    }
    haystack.to_lowercase().contains(needle)
}

fn metadata_matches(row: &MemoRecord, query: &str) -> bool {
    query.is_empty()
        || contains_folded(row.display_title(), query)
        || contains_folded(&row.excerpt, query)
        || row.tags.iter().any(|tag| contains_folded(tag, query))
}

fn body_matches(row: &MemoRecord, note: &super::ActiveMemo, query: &str) -> bool {
    note.id == row.id
        && note.content_hash == row.content_hash
        && (!row.content_hash.is_empty() || note.revision == row.revision)
        && contains_folded(&note.markdown, query)
}

fn merge_results(mut server: Vec<MemoRecord>, local: Vec<MemoRecord>) -> Vec<MemoRecord> {
    let mut seen: HashSet<_> = server.iter().map(|row| row.id.clone()).collect();
    server.extend(local.into_iter().filter(|row| seen.insert(row.id.clone())));
    server
}

/// Tasks whose title or note holds the query. Deleted tasks stay out, so a search never
/// surfaces something the task list cannot open.
fn matching_todos(todos: &[super::TodoRecord], query: &str) -> Vec<super::TodoRecord> {
    todos
        .iter()
        .filter(|todo| {
            !todo.is_deleted && (contains_folded(&todo.title, query) || contains_folded(&todo.note, query))
        })
        .cloned()
        .collect()
}

fn match_excerpt(markdown: &str, query: &str) -> Option<String> {
    let line = markdown.lines().find(|line| line.to_lowercase().contains(query))?;
    let folded = line.to_lowercase();
    let before = folded[..folded.find(query)?].chars().count();
    let start = before.saturating_sub(36);
    let end = start + 145;
    let text: String = line.chars().skip(start).take(end - start).collect();
    Some(format!("{}{text}{}", if start > 0 { "…" } else { "" }, if line.chars().count() > end { "…" } else { "" }))
}

impl App {
    pub fn panda_search(&mut self, query: String) {
        self.panda.search.clone_from(&query);
        self.panda.list_generation = self.panda.list_generation.wrapping_add(1);
        let target = SearchTarget::List(self.panda.list_generation);
        let scope = Scope::new(&self.panda);
        let token = self.panda.search_token.clone();
        let search_id = token.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        self.panda_run_search(query, scope, target, token, search_id);
    }

    pub(crate) fn panda_search_global(&mut self, query: String) {
        let query = query.trim().to_owned();
        self.panda.global_search.clear();
        if query.is_empty() {
            return;
        }
        self.panda.global_search.query.clone_from(&query);
        self.panda.global_search.local_only = !self.panda.connected;
        let token = self.panda.global_search.token.clone();
        let search_id = token.load(Ordering::Relaxed);
        self.panda_run_search(query, Scope::default(), SearchTarget::Global(search_id), token, search_id);
    }

    fn panda_run_search(&mut self, query: String, scope: Scope, target: SearchTarget, token: Arc<AtomicU64>, search_id: u64) {
        let generation = CONNECT_GENERATION.load(Ordering::Relaxed);
        let needle = query.trim().to_lowercase();
        let url = self.panda.server_url.clone();
        let api = client().lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|_| self.panda.connected);
        let source = self.panda.snapshot.as_ref().map_or(self.panda.memos.as_slice(), cache::Snapshot::memos_for_search);
        let candidates: Vec<_> = source.iter().filter(|row| scope.includes(row)).cloned().collect();
        let todo_source = self.panda.snapshot.as_ref().map_or(self.panda.todos.as_slice(), cache::Snapshot::todos_for_search);
        let todo_hits = if target.is_global() && !needle.is_empty() {
            matching_todos(todo_source, &needle)
        } else {
            Vec::new()
        };
        let immediate = candidates.iter().filter(|row| metadata_matches(row, &needle)).cloned().collect();
        let scan_local = !needle.is_empty() && !url.is_empty() && !candidates.is_empty();
        let loading = api.is_some() || scan_local;
        target.publish(&mut self.panda, immediate, loading, None);
        target.publish_todos(&mut self.panda, todo_hits);
        if !loading {
            return;
        }
        thread::spawn(move || {
            let is_current = || token.load(Ordering::Relaxed) == search_id && CONNECT_GENERATION.load(Ordering::Relaxed) == generation;
            if !needle.is_empty() {
                thread::sleep(Duration::from_millis(150));
            }
            if !is_current() { return; }
            let mut local = Vec::new();
            for mut row in candidates {
                if !is_current() { return; }
                if metadata_matches(&row, &needle) {
                    local.push(row);
                } else if scan_local && let Some(note) = cache::read_note(&url, &row.id).filter(|note| body_matches(&row, note, &needle)) {
                    if target.is_global() && let Some(excerpt) = match_excerpt(&note.markdown, &needle) {
                        row.excerpt = excerpt;
                    }
                    local.push(row);
                }
            }
            let interim = local.clone();
            let waiting = api.is_some() && (target.is_global() || interim.is_empty());
            bridge::update_from_worker(move |app, _| {
                if CONNECT_GENERATION.load(Ordering::Relaxed) == generation {
                    target.publish(&mut app.panda, interim, waiting, None);
                }
            });
            let Some(api) = api else { return; };
            if !is_current() { return; }
            let remote = runtime().block_on(async {
                tokio::time::timeout(Duration::from_secs(8), async {
                    if target.is_global() {
                        let path = format!("/memos?limit=200&trash=false&q={}", encode_query(&query));
                        api.request::<MemoPage>(reqwest::Method::GET, &path, None).await.map(|page| page.items)
                    } else {
                        api.list_memos(scope.notebook.as_deref(), Some(&query), scope.trash).await
                    }
                })
                    .await.map_err(|_| "Search timed out".to_string())?.map_err(|err| err.message)
            });
            bridge::update_from_worker(move |app, _| {
                if CONNECT_GENERATION.load(Ordering::Relaxed) != generation {
                    return;
                }
                match remote {
                    Ok(mut rows) => {
                        rows.retain(|row| scope.includes(row));
                        let results = if target.is_global() {
                            merge_results(local, rows)
                        } else if needle.is_empty() {
                            rows
                        } else {
                            merge_results(rows, local)
                        };
                        target.publish(&mut app.panda, results, false, Some(Ok(())));
                    }
                    Err(error) => target.publish(&mut app.panda, local, false, Some(Err(error))),
                }
            });
        });
    }
}

#[cfg(test)]
#[path = "panda_search_tests.rs"]
mod tests;
