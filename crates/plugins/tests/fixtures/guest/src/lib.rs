// Rebuild with:
// cargo build --release --target wasm32-wasip2 --manifest-path crates/plugins/tests/fixtures/guest/Cargo.toml
// and copy target/wasm32-wasip2/release/plugin_guest.wasm to ../guest.wasm.
#![no_std]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicUsize, Ordering};

wit_bindgen::generate!({ path: "../../../wit", world: "plugin" });

#[repr(align(16))]
struct Arena(UnsafeCell<[u8; 1024 * 1024]>);
unsafe impl Sync for Arena {}

static ARENA: Arena = Arena(UnsafeCell::new([0; 1024 * 1024]));
static NEXT: AtomicUsize = AtomicUsize::new(0);

struct BumpAlloc;

unsafe impl GlobalAlloc for BumpAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let start = NEXT.fetch_add(layout.size() + layout.align(), Ordering::Relaxed);
        let aligned = (start + layout.align() - 1) & !(layout.align() - 1);
        let base = ARENA.0.get() as *mut u8;
        if aligned + layout.size() > 1024 * 1024 {
            return core::ptr::null_mut();
        }
        unsafe { base.add(aligned) }
    }

    unsafe fn dealloc(&self, _ptr: *mut u8, _layout: Layout) {}
}

#[global_allocator]
static ALLOC: BumpAlloc = BumpAlloc;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cabi_realloc(
    old_ptr: *mut u8,
    old_len: usize,
    align: usize,
    new_len: usize,
) -> *mut u8 {
    let layout = unsafe { Layout::from_size_align_unchecked(new_len.max(1), align.max(1)) };
    let new_ptr = unsafe { ALLOC.alloc(layout) };
    if !old_ptr.is_null() && !new_ptr.is_null() {
        unsafe { core::ptr::copy_nonoverlapping(old_ptr, new_ptr, old_len.min(new_len)) };
    }
    new_ptr
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}

struct Component;

impl Guest for Component {
    fn init() -> Result<(), String> {
        Ok(())
    }

    fn handle_route(
        method: String,
        path: String,
        _headers: Vec<(String, String)>,
        _body: Vec<u8>,
    ) -> Result<HttpResponse, String> {
        Ok(HttpResponse {
            status: 200,
            headers: alloc::vec![("content-type".into(), "text/plain".into())],
            body: alloc::format!("{method} {path}").into_bytes(),
        })
    }

    fn handle_hook(_event: String, _collection: String, payload: Vec<u8>) -> Result<Vec<u8>, String> {
        Ok(payload)
    }

    fn handle_cron(_name: String) -> Result<(), String> {
        Ok(())
    }
}

export!(Component);
