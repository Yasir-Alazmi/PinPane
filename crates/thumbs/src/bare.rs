//! What the standard library would bring, in a few lines: it is most of the size otherwise.

use core::alloc::{GlobalAlloc, Layout};
use core::ptr::null_mut;

use windows::Win32::System::Memory::{GetProcessHeap, HEAP_FLAGS, HeapAlloc, HeapFree};
use windows::Win32::System::Threading::ExitProcess;

struct Heap;

/// What the process heap promises on 64-bit Windows; nothing here asks for more.
const HEAP_ALIGN: usize = 16;

// SAFETY: every block comes from the process heap and goes back to it.
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.align() > HEAP_ALIGN {
            return null_mut();
        }
        // SAFETY: the heap handle is valid for the life of the process.
        unsafe { GetProcessHeap().map_or(null_mut(), |heap| HeapAlloc(heap, HEAP_FLAGS(0), layout.size()).cast()) }
    }

    unsafe fn dealloc(&self, block: *mut u8, _: Layout) {
        // SAFETY: `block` came from `alloc` above.
        unsafe {
            if let Ok(heap) = GetProcessHeap() {
                let _ = HeapFree(heap, HEAP_FLAGS(0), Some(block.cast()));
            }
        }
    }
}

#[global_allocator]
static HEAP: Heap = Heap;

/// Ends the process Windows keeps for thumbnails; the file then shows its icon.
#[panic_handler]
fn stop(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: takes no pointers.
    unsafe { ExitProcess(3) }
}

/// The GNU target asks for it by name even when a panic never unwinds.
#[cfg(target_env = "gnu")]
#[unsafe(no_mangle)]
extern "C" fn rust_eh_personality() {}

/// The C runtime, inside the library: a machine may not have it as a file.
#[cfg(target_env = "msvc")]
#[link(name = "libcmt")]
#[link(name = "libvcruntime")]
#[link(name = "libucrt")]
unsafe extern "C" {}
