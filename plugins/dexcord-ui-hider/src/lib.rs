//! Dexcord UI Hider Plugin - Hides unwanted UI elements.

#![no_std]

use core::panic::PanicInfo;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

#[no_mangle]
pub extern "C" fn init() {
    // In real implementation:
    // 1. Read hidden_elements from settings
    // 2. Hook UI registries to filter out hidden elements
    // 3. Apply on UI rebuild
}