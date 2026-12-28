//! Discord builds whose addresses and layouts were verified on the real binary.
//!
//! A build is identified by the BLAKE3 hash of `Discord.exe`, so an update
//! never inherits another build's addresses.

/// Addresses (relative to the module base) needed to draw inside one build.
#[derive(Debug)]
pub struct Build {
    pub version: &'static str,
    pub hash: &'static str,
    /// `Window::draw_roots`, which paints the whole frame: the root view, then
    /// popovers, dialogs and tooltips. Primitives added when it returns land on
    /// top of all of them.
    pub draw_roots: usize,
    /// First bytes of `draw_roots`, checked before it is patched.
    pub draw_roots_prologue: [u8; 16],
    /// `Scene::insert_primitive`.
    pub insert_primitive: usize,
    pub insert_prologue: [u8; 16],
    /// The part of `insert_primitive` that files a primitive under its kind.
    /// Its third argument is the layer order the frame is sorted by.
    pub push_primitive: usize,
    pub push_prologue: [u8; 16],
    /// `Window::draw`, whose first argument is the window.
    pub window_draw: usize,
    pub window_draw_prologue: [u8; 16],
    /// `WindowInvalidator::set_dirty`: asks for an ordinary, cached redraw on
    /// the next frame.
    pub set_dirty: usize,
    pub set_dirty_prologue: [u8; 16],
    /// Offset in `Window` of the pointer to its invalidator, whose borrow flag
    /// is at `0x10`.
    pub invalidator: usize,
    /// Window message on which GPUI redraws from scratch; slow, so it is only
    /// used to obtain the first frame.
    pub force_frame: u32,
    /// `Interactivity::compute_style_internal`, which hands an element's style
    /// to layout and painting through its first argument.
    pub compute_style: usize,
    pub compute_style_prologue: [u8; 16],
    /// Offset in `Interactivity`, the second argument of `compute_style`, of
    /// the element's own `Option<ElementId>`.
    pub element_id: usize,
    /// `TaffyLayoutEngine::request_layout`, hooked to add a node of our own to
    /// the row of the title bar's back and forward arrows.
    pub request_layout: usize,
    pub request_layout_prologue: [u8; 16],
    /// `TaffyLayoutEngine::layout_bounds`, called to learn where it landed.
    pub layout_bounds: usize,
    pub layout_bounds_prologue: [u8; 16],
    /// `Window::layout_bounds`, hooked to learn where a message box's buttons
    /// are in the window.
    pub window_layout_bounds: usize,
    pub window_layout_bounds_prologue: [u8; 16],
    /// Offsets in `Window` of its layout engine and of the stack of ids around
    /// the element being laid out.
    pub layout_engine: usize,
    pub id_stack: usize,
}

pub const VERIFIED_BUILDS: &[Build] = &[Build {
    version: "2.0.102170",
    hash: "fa8f548f406bbd7cae866d4c906e487738d8b76a476d1ff2a1d4fcb9e580a8eb",
    draw_roots: 0x0b94_19e0,
    draw_roots_prologue: [
        0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0xb8, 0xe8, 0x16,
        0x00,
    ],
    insert_primitive: 0x0b8c_84a0,
    insert_prologue: [
        0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0x50, 0x01,
        0x00,
    ],
    push_primitive: 0x0b8c_7940,
    push_prologue: [
        0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec,
        0x28,
    ],
    window_draw: 0x0b96_d590,
    window_draw_prologue: [
        0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec,
        0x48,
    ],
    set_dirty: 0x0b90_9440,
    set_dirty_prologue: [
        0x55, 0x56, 0x53, 0x48, 0x83, 0xec, 0x60, 0x48, 0x8d, 0x6c, 0x24, 0x60, 0x48, 0xc7, 0x45,
        0xf8,
    ],
    invalidator: 0x3980,
    force_frame: 0x82b7,
    compute_style: 0x0cf9_b950,
    compute_style_prologue: [
        0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec,
        0xd8,
    ],
    element_id: 0x3c8,
    request_layout: 0x0cfa_7cb0,
    request_layout_prologue: [
        0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec,
        0x88,
    ],
    layout_bounds: 0x0cfa_9c80,
    layout_bounds_prologue: [
        0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec, 0xd8, 0x00, 0x00, 0x00,
        0x44,
    ],
    window_layout_bounds: 0x0b95_b6d0,
    window_layout_bounds_prologue: [
        0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0xa0, 0x00, 0x00, 0x00, 0x44, 0x0f, 0x29, 0xa4, 0x24,
        0x90,
    ],
    layout_engine: 0x2988,
    id_stack: 0x3c60,
}];
