//! The application core as a WebAssembly module, for pages without a server.
//!
//! The module imports nothing. The page passes the time in and saves what `traddy_drain` reports.
//!
//! # Memory rules
//! Every text or blob crosses the border as a pointer and a length in the module's memory.
//! * The page asks for room with `traddy_alloc(len)`, writes its bytes there and passes the pair to one function.
//!   That function takes the buffer over and frees it.
//! * A function that answers returns one 64-bit number: the pointer in the upper half, the length in the lower
//!   half. The page copies the bytes and gives the buffer back with `traddy_dealloc(pointer, length)`.
//!   Zero means "no answer".
//! * A pair that is not exactly a buffer handed out by this module is refused, never read. The buffers are owned
//!   by a table on this side, so no pointer from outside is ever followed and this crate has no `unsafe` block.
//! * Any call may move or grow the memory: the page must look at `memory.buffer` afresh after each one.
//!
//! A panic aborts the module. `traddy_last_words` can still be read once afterwards; then the page must drop the
//! instance and open a new one from what it saved.
#![allow(unsafe_code)] // Only for `#[unsafe(no_mangle)]`: exported names have to be unique, and the prefix sees to it.

mod engine;
mod kept;

pub use engine::{Answer, Engine, failure};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use traddy_domain::ApiError;

thread_local! {
    /// Buffers in the page's hands, by address.
    static BUFFERS: RefCell<BTreeMap<usize, Vec<u8>>> = const { RefCell::new(BTreeMap::new()) };
    static ENGINE: RefCell<Option<Engine>> = const { RefCell::new(None) };
    static LAST_WORDS: Cell<u64> = const { Cell::new(0) };
}

fn hand_out(mut bytes: Vec<u8>) -> u64 {
    let len = bytes.len();
    if u32::try_from(len).is_err() {
        return 0;
    }
    // An empty vector has no address of its own, so it gets one byte of room.
    bytes.reserve(usize::from(len == 0));
    let at = bytes.as_ptr() as usize;
    let taken = BUFFERS.try_with(|b| b.try_borrow_mut().map(|mut b| b.insert(at, bytes)).is_ok());
    if taken == Ok(true) { ((at as u64) << 32) | len as u64 } else { 0 }
}

/// Takes a buffer back. `None` when the pair is not exactly one that was handed out.
fn take_back(at: usize, len: usize) -> Option<Vec<u8>> {
    BUFFERS.with_borrow_mut(|b| if b.get(&at)?.len() == len { b.remove(&at) } else { None })
}

fn take_text(at: usize, len: usize) -> Option<String> {
    String::from_utf8(take_back(at, len)?).ok()
}

fn with_engine<T>(f: impl FnOnce(&mut Engine) -> T) -> Option<T> {
    ENGINE.with_borrow_mut(|e| e.as_mut().map(f))
}

/// Room for `len` bytes for the page to fill. Zero when there is no memory left.
#[unsafe(no_mangle)]
pub extern "C" fn traddy_alloc(len: usize) -> usize {
    let mut v = Vec::new();
    if v.try_reserve_exact(len.max(1)).is_err() {
        return 0;
    }
    v.resize(len, 0u8);
    (hand_out(v) >> 32) as usize
}

/// Gives a buffer back. Returns 1, or 0 when the pair is unknown and nothing was freed.
#[unsafe(no_mangle)]
pub extern "C" fn traddy_dealloc(at: usize, len: usize) -> u32 {
    u32::from(take_back(at, len).is_some())
}

/// Starts a new engine on what the page saved: `{"docs": [[collection, id, json]], "audit": [json], "blobs":
/// [key]}`. Returns 1, or 0 when the buffer is not readable text.
#[unsafe(no_mangle)]
pub extern "C" fn traddy_open(at: usize, len: usize) -> u32 {
    std::panic::set_hook(Box::new(|info| {
        // Best effort: the table may be in use at this very moment, and then there are no last words.
        LAST_WORDS.set(hand_out(info.to_string().into_bytes()));
    }));
    let Some(saved) = take_text(at, len) else { return 0 };
    ENGINE.set(Some(Engine::new(&saved)));
    1
}

/// Answers one request envelope at the time `now` (milliseconds since 1970, UTC). The answer is the usual
/// envelope, or `{"needs": [key]}`: then the page hands those blobs over with `traddy_blob_write` and asks again.
#[unsafe(no_mangle)]
pub extern "C" fn traddy_call(now: f64, at: usize, len: usize) -> u64 {
    let Some(request) = take_text(at, len) else {
        return hand_out(failure(&ApiError::invalid("The request is not readable text.")).into_bytes());
    };
    let answer = match with_engine(|e| e.call(now as i64, &request)) {
        Some(Answer::Done(json)) => json,
        Some(Answer::Needs(keys)) => serde_json::json!({ "needs": keys }).to_string(),
        None => failure(&ApiError::internal("Traddy's engine is not open.")),
    };
    hand_out(answer.into_bytes())
}

/// Changes since the last call, as a JSON list in the order they were made. Blobs are named only.
#[unsafe(no_mangle)]
pub extern "C" fn traddy_drain() -> u64 {
    with_engine(|e| e.drain()).map_or(0, |json| hand_out(json.into_bytes()))
}

/// The bytes of a blob, or zero when the engine does not hold it.
#[unsafe(no_mangle)]
pub extern "C" fn traddy_blob_read(at: usize, len: usize) -> u64 {
    let Some(key) = take_text(at, len) else { return 0 };
    with_engine(|e| e.blob(&key)).flatten().map_or(0, hand_out)
}

/// Hands over a blob the engine asked for. A zero `found` says that the page does not have it after all; the
/// second pair is then ignored. Returns 1 when the buffers were understood.
#[unsafe(no_mangle)]
pub extern "C" fn traddy_blob_write(key_at: usize, key_len: usize, at: usize, len: usize, found: u32) -> u32 {
    let key = take_text(key_at, key_len);
    let bytes = if found == 0 { None } else { take_back(at, len) };
    let (Some(key), true) = (key, found == 0 || bytes.is_some()) else { return 0 };
    u32::from(with_engine(|e| e.load_blob(&key, bytes)).is_some())
}

/// Tells the engine why changes are not being saved. An empty text says that they are.
#[unsafe(no_mangle)]
pub extern "C" fn traddy_storage_trouble(at: usize, len: usize) -> u32 {
    let Some(note) = take_text(at, len) else { return 0 };
    u32::from(with_engine(|e| e.set_storage_trouble((!note.is_empty()).then_some(note))).is_some())
}

/// Why the module stopped. Only useful after a trap; the only export that may still be called then.
#[unsafe(no_mangle)]
pub extern "C" fn traddy_last_words() -> u64 {
    LAST_WORDS.get()
}

#[cfg(test)]
mod tests;
