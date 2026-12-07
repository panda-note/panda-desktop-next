use super::*;

#[test]
fn empty_trash_uses_only_items_still_in_the_confirmed_selection() {
    let confirmed = HashSet::from(["keep-in-selection".into(), "already-restored".into()]);
    let current = vec![TrashEntry::Note("keep-in-selection".into()), TrashEntry::Note("added-after-confirmation".into())];
    let picked = confirmed_entries(current, &confirmed).map(|entry| entry.id().to_owned()).collect::<Vec<_>>();
    assert_eq!(picked, ["keep-in-selection"]);
}
