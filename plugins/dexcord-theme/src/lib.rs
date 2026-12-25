//! Dexcord Theme Plugin - Custom theme support.

#![no_std]

use core::panic::PanicInfo;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

#[no_mangle]
pub extern "C" fn init() {
    // In real implementation:
    // 1. Hook GPUI theme system
    // 2. Apply custom CSS/styles
    // 3. Watch for setting changes
}