use super::*;

#[test]
fn full_text_finds_text_outside_the_excerpt_and_preserves_server_results() {
    let row = MemoRecord { id: "local".into(), title: Some("Travel".into()), excerpt: "The trip".into(),
        content_hash: "current".into(), ..Default::default() };
    let body = super::super::ActiveMemo { id: row.id.clone(), content_hash: "current".into(),
        markdown: "First paragraph.\n\n正文深处的搜索词".into(), ..Default::default() };
    assert!(!metadata_matches(&row, "搜索词"));
    assert!(body_matches(&row, &body, "搜索词"));
    let older = super::super::ActiveMemo { content_hash: "older".into(), ..body };
    assert!(!body_matches(&row, &older, "搜索词"));
    let server = MemoRecord { id: "remote".into(), ..Default::default() };
    let results = merge_results(vec![server, row.clone()], vec![row]);
    assert_eq!(results.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), ["remote", "local"]);
}

#[test]
fn global_search_keeps_the_notebook_filter_and_list_while_accepting_matches_elsewhere() {
    let mut state = PandaState::default();
    let visible = MemoRecord { id: "current".into(), notebook_id: "work".into(), is_pinned: true, ..Default::default() };
    let elsewhere = MemoRecord { id: "elsewhere".into(), notebook_id: "personal".into(), is_archived: true, ..Default::default() };
    let deleted = MemoRecord { is_deleted: true, ..elsewhere.clone() };
    state.selected_notebook = Some("work".into());
    state.pinned_only = true;
    state.memos.push(visible.clone());
    let list = Scope::new(&state);
    let global = Scope::default();
    assert!(!list.includes(&elsewhere));
    assert!(global.includes(&elsewhere));
    assert!(!global.includes(&deleted));
    let previous = SearchTarget::Global(0);
    previous.publish(&mut state, vec![elsewhere.clone()], false, Some(Ok(())));
    assert_eq!(state.global_search.results[0].id, "elsewhere");
    assert_eq!(state.memos[0].id, "current");
    assert_eq!(state.selected_notebook.as_deref(), Some("work"));
    assert!(state.pinned_only);
    state.global_search.clear();
    previous.publish(&mut state, vec![elsewhere], false, Some(Ok(())));
    assert!(state.global_search.results.is_empty());
}

#[test]
fn the_cached_excerpt_includes_the_match_in_a_long_multibyte_line() {
    let text = format!("首段\n\n{}匹配词{}", "正文".repeat(100), "更多".repeat(100));
    let excerpt = match_excerpt(&text, "匹配词").unwrap();
    assert!(excerpt.contains("匹配词"));
    assert!(excerpt.starts_with('…') && excerpt.ends_with('…'));
    assert!(excerpt.chars().count() <= 147);
}
