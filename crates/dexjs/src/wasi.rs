//! Answers, from inside the sandbox, for the calls the C library would import:
//! the engine gets no files, environment, standard streams or network.
//!
//! Defining the symbol an import is declared under makes the linker use the
//! definition instead.

const OK: u32 = 0;
const BAD_DESCRIPTOR: u32 = 8;

macro_rules! answer {
    ($name:ident($($arg:ident: $type:ty),*) $body:expr) => {
        #[no_mangle]
        extern "C" fn $name($($arg: $type),*) -> u32 {
            $body
        }
    };
}

answer!(__imported_wasi_snapshot_preview1_environ_get(_list: *mut u32, _text: *mut u8) OK);
answer!(__imported_wasi_snapshot_preview1_environ_sizes_get(count: *mut u32, size: *mut u32) {
    // SAFETY: the C library passes two places for the answer.
    unsafe {
        *count = 0;
        *size = 0;
    }
    OK
});
answer!(__imported_wasi_snapshot_preview1_clock_time_get(_clock: u32, _precision: u64, nanos: *mut u64) {
    // SAFETY: the C library passes a place for the answer.
    unsafe { *nanos = crate::now_millis().saturating_mul(1_000_000) };
    OK
});
answer!(__imported_wasi_snapshot_preview1_fd_close(_fd: u32) BAD_DESCRIPTOR);
answer!(__imported_wasi_snapshot_preview1_fd_fdstat_get(_fd: u32, _stat: *mut u8) BAD_DESCRIPTOR);
answer!(__imported_wasi_snapshot_preview1_fd_seek(_fd: u32, _by: i64, _from: u32, _at: *mut u64) BAD_DESCRIPTOR);
answer!(__imported_wasi_snapshot_preview1_fd_write(_fd: u32, _parts: *const u32, _count: usize, _written: *mut usize) BAD_DESCRIPTOR);

// Linked in by the TypeScript parser, which can load files it is never asked to.
answer!(__imported_wasi_snapshot_preview1_fd_filestat_get(_fd: u32, _stat: *mut u8) BAD_DESCRIPTOR);
answer!(__imported_wasi_snapshot_preview1_fd_prestat_get(_fd: u32, _stat: *mut u8) BAD_DESCRIPTOR);
answer!(__imported_wasi_snapshot_preview1_fd_prestat_dir_name(_fd: u32, _name: *mut u8, _length: usize) BAD_DESCRIPTOR);
answer!(__imported_wasi_snapshot_preview1_fd_read(_fd: u32, _parts: *const u32, _count: usize, _read: *mut usize) BAD_DESCRIPTOR);
answer!(__imported_wasi_snapshot_preview1_path_filestat_get(_fd: u32, _flags: u32, _path: *const u8, _length: usize, _stat: *mut u8) BAD_DESCRIPTOR);
answer!(__imported_wasi_snapshot_preview1_path_open(_fd: u32, _follow: u32, _path: *const u8, _length: usize, _open: u32, _rights: u64, _inherited: u64, _flags: u32, _opened: *mut u32) BAD_DESCRIPTOR);

#[no_mangle]
extern "C" fn __imported_wasi_snapshot_preview1_proc_exit(_code: u32) -> ! {
    std::process::abort()
}
