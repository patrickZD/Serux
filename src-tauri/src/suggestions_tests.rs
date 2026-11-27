//! The book of suggested commands (T141, ADR-0042).

use super::{ClaimError, SuggestionBook};

fn counter() -> impl FnMut() -> String {
    let mut n = 0;
    move || {
        n += 1;
        format!("sug-{n}")
    }
}

fn cmds(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn suggestions_the_same_item_gives_the_same_ids_again() {
    let book = SuggestionBook::default();
    let mut next = counter();
    let a = book.offer(7, &cmds(&["ls", "pwd"]), &mut next);
    let b = book.offer(7, &cmds(&["ls", "pwd"]), &mut next);
    assert_eq!(a, b);
    assert_eq!(a.len(), 2);
    assert_ne!(a[0].id, a[1].id);
    assert!(a.iter().all(|o| o.open));
}

#[test]
fn suggestions_a_click_gets_the_stored_text_and_an_unknown_id_gets_nothing() {
    let book = SuggestionBook::default();
    let offers = book.offer(1, &cmds(&["uname -a"]), &mut counter());
    assert_eq!(book.claim(&offers[0].id).unwrap(), "uname -a");
    assert_eq!(book.claim("sug-999"), Err(ClaimError::Unknown));
    // A command text is not an id.
    assert_eq!(book.claim("uname -a"), Err(ClaimError::Unknown));
}

#[test]
fn suggestions_an_id_in_use_or_used_cannot_be_claimed_again() {
    let book = SuggestionBook::default();
    let id = book.offer(1, &cmds(&["ls"]), &mut counter())[0].id.clone();
    book.claim(&id).unwrap();
    assert_eq!(book.claim(&id), Err(ClaimError::Used), "click in progress");
    book.settle(&id, true);
    assert_eq!(book.claim(&id), Err(ClaimError::Used), "already run");
    assert!(!book.offer(1, &cmds(&["ls"]), &mut counter())[0].open);
}

#[test]
fn suggestions_a_refused_click_gives_the_id_back() {
    let book = SuggestionBook::default();
    let id = book.offer(1, &cmds(&["ls"]), &mut counter())[0].id.clone();
    book.claim(&id).unwrap();
    book.settle(&id, false);
    assert_eq!(book.claim(&id).unwrap(), "ls");
}

#[test]
fn suggestions_a_new_conversation_forgets_every_id() {
    let book = SuggestionBook::default();
    let id = book.offer(1, &cmds(&["ls"]), &mut counter())[0].id.clone();
    book.clear();
    assert_eq!(book.claim(&id), Err(ClaimError::Unknown));
}
