//! Thin application entry point; tests compile the library once.
// The Windows process heap serialises the many small allocations the simulation makes on its worker
// threads; mimalloc keeps per-thread free lists. Results never depend on the allocator.
#[global_allocator]
static ALLOC: aoww::AppAllocator = aoww::AppAllocator;

fn main() {
    aoww::run();
}
