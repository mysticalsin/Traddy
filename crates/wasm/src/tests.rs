use super::*;
use crate::kept::Kept;
use traddy_app::{Change, Store};

fn lend(bytes: &[u8]) -> (usize, usize) {
    let v = bytes.to_vec();
    let at = v.as_ptr() as usize;
    BUFFERS.with_borrow_mut(|b| b.insert(at, v));
    (at, bytes.len())
}

#[test]
fn only_exact_buffers_are_accepted() {
    let (at, len) = lend(b"hello");
    assert_eq!(take_back(at, len + 1), None);
    assert_eq!(take_back(at + 1, len), None);
    assert_eq!(traddy_dealloc(at, usize::MAX), 0);
    assert_eq!(take_back(at, len).as_deref(), Some(&b"hello"[..]));
    assert_eq!(traddy_dealloc(at, len), 0, "a buffer can be given back once");
    assert_eq!(traddy_alloc(usize::MAX), 0, "impossible sizes are refused");
}

#[test]
fn text_that_is_not_text_is_refused_and_freed() {
    let (at, len) = lend(&[0xff, 0xfe]);
    assert_eq!(traddy_open(at, len), 0);
    assert_eq!(traddy_dealloc(at, len), 0);
}

#[test]
fn a_blob_that_is_away_stops_the_request_and_undoes_it() {
    let mut s = Kept::default();
    s.preload("a", "1", "old");
    s.announce_blob("bars/x".into());
    s.begin().unwrap();
    s.put("a", "1", "new").unwrap();
    assert!(s.get_blob("bars/x").is_err());
    // The caller swallowed the error and went on: the commit still refuses.
    assert!(s.commit().is_err());
    assert_eq!(s.get("a", "1").unwrap().as_deref(), Some("old"));
    assert!(s.drain().is_empty());
    assert_eq!(s.take_wanted(), ["bars/x"]);
    s.load_blob("bars/x", Some(vec![1]));
    s.begin().unwrap();
    assert_eq!(s.get_blob("bars/x").unwrap(), Some(vec![1]));
    s.commit().unwrap();
}

#[test]
fn blobs_that_are_away_can_be_listed_replaced_deleted_and_brought_back_by_a_rollback() {
    let mut s = Kept::default();
    s.announce_blob("bars/x".into());
    s.announce_blob("bars/y".into());
    s.begin().unwrap();
    s.delete_blob("bars/x").unwrap();
    s.put_blob("bars/y", &[2]).unwrap();
    assert_eq!(s.blob_keys().unwrap(), ["bars/y"]);
    s.rollback().unwrap();
    assert_eq!(s.blob_keys().unwrap(), ["bars/x", "bars/y"]);
    assert!(s.get_blob("bars/x").is_err());
    s.take_wanted();
    s.begin().unwrap();
    s.delete_blob("bars/x").unwrap();
    s.commit().unwrap();
    assert_eq!(s.drain().last(), Some(&Change::DeleteBlob { key: "bars/x".into() }));
    // A late answer from storage must not bring a deleted blob back.
    s.load_blob("bars/x", Some(vec![1]));
    assert_eq!(s.get_blob("bars/x").unwrap(), None);
}

#[test]
fn damaged_data_is_reported_and_never_written_over() {
    let mut e = Engine::new("{\"docs\": 1}");
    let Answer::Done(a) = e.call(1, r#"{"method":"system.status","params":{}}"#) else { panic!("no blobs are needed") };
    assert!(a.contains("\"ok\":false") && a.contains("Erase everything"), "{a}");
    assert_eq!(e.drain(), "[]");
    let Answer::Done(a) = e.call(2, r#"{"method":"system.erase","params":{"confirm":"erase"}}"#) else { panic!("no blobs are needed") };
    assert!(a.contains("\"ok\":false"), "the exact word is needed: {a}");
    let Answer::Done(a) = e.call(3, r#"{"method":"system.erase","params":{"confirm":"ERASE"}}"#) else { panic!("no blobs are needed") };
    assert!(a.contains("\"ok\":true"), "{a}");
    assert!(e.drain().starts_with(r#"[{"op":"erase"}"#));
}
