#![no_std]

mod app;
mod board;
mod config;
mod devices;
mod network;
mod resources;
mod tasks;

pub use app::run;
#[cfg(feature = "inspect-w25q64")]
pub use config::flash::{CLIENT_QUEUE_END, CLIENT_QUEUE_START};
#[cfg(any(feature = "erase-w25q64", feature = "inspect-w25q64"))]
pub use devices::flash::init_for_maintenance;

use defmt_rtt as _; // global logger

use embassy_stm32 as _; // memory layout

use panic_probe as _;

// same panicking *behavior* as `panic-probe` but doesn't print a panic message
// this prevents the panic message being printed *twice* when `defmt::panic` is invoked
#[defmt::panic_handler]
fn panic() -> ! {
    cortex_m::asm::udf()
}

/// Terminates the application.
pub fn exit() -> ! {
    loop {
        cortex_m::asm::bkpt();
    }
}

/// Hardfault handler.
#[cortex_m_rt::exception]
unsafe fn HardFault(_frame: &cortex_m_rt::ExceptionFrame) -> ! {
    loop {
        cortex_m::asm::bkpt();
    }
}

// defmt-test 0.3.0 has the limitation that this `#[tests]` attribute can only be used
// once within a crate. the module can be in any file but there can only be at most
// one `#[tests]` module in this library crate
#[cfg(test)]
#[defmt_test::tests]
mod unit_tests {
    use defmt::assert;

    #[test]
    fn it_works() {
        assert!(true)
    }
}
