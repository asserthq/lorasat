#[defmt::global_logger]
struct NullLogger;

unsafe impl defmt::Logger for NullLogger {
    fn acquire() {}
    unsafe fn flush() {}
    unsafe fn release() {}
    unsafe fn write(_bytes: &[u8]) {}
}

#[defmt::panic_handler]
fn defmt_panic() -> ! {
    panic!("defmt panic")
}

defmt::timestamp!("");

#[unsafe(no_mangle)]
static __DEFMT_MARKER_TRACE_START: u8 = 0;
#[unsafe(no_mangle)]
static __DEFMT_MARKER_TRACE_END: u8 = 0;
#[unsafe(no_mangle)]
static __DEFMT_MARKER_DEBUG_START: u8 = 0;
#[unsafe(no_mangle)]
static __DEFMT_MARKER_DEBUG_END: u8 = 0;
#[unsafe(no_mangle)]
static __DEFMT_MARKER_INFO_START: u8 = 0;
#[unsafe(no_mangle)]
static __DEFMT_MARKER_INFO_END: u8 = 0;
#[unsafe(no_mangle)]
static __DEFMT_MARKER_WARN_START: u8 = 0;
#[unsafe(no_mangle)]
static __DEFMT_MARKER_WARN_END: u8 = 0;
#[unsafe(no_mangle)]
static __DEFMT_MARKER_ERROR_START: u8 = 0;
#[unsafe(no_mangle)]
static __DEFMT_MARKER_ERROR_END: u8 = 0;
