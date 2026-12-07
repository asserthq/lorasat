#![no_std]
#![no_main]

use core::future::pending;
use defmt::{info, warn};
use embassy_executor::Spawner;
use embassy_time::{Duration, with_timeout};
use embedded_storage_async::nor_flash::ReadNorFlash;

const MIB: usize = 1024 * 1024;
const CAPACITY: usize = 8 * MIB;
const ERASE_TIMEOUT: Duration = Duration::from_secs(180);
const READ_TIMEOUT: Duration = Duration::from_secs(2);

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let mut flash = with_timeout(ERASE_TIMEOUT, firmware_lib::init_for_maintenance())
        .await
        .expect("W25Q64 detection timed out")
        .expect("Winbond SPI flash detection failed");
    let capacity = flash.capacity();
    assert_eq!(
        capacity, CAPACITY,
        "Unexpected SPI flash capacity; erase refused"
    );

    warn!("Erasing all 8 MiB of external W25Q64. Do not reset or power off.");
    with_timeout(ERASE_TIMEOUT, flash.erase_chip())
        .await
        .expect("Chip erase timed out; flash may still be busy")
        .expect("Chip erase failed");

    info!("Chip erase finished; verifying every byte");
    let mut buffer = [0; 4096];
    for offset in (0..CAPACITY).step_by(buffer.len()) {
        with_timeout(READ_TIMEOUT, flash.read(offset as u32, &mut buffer))
            .await
            .expect("W25Q64 verification read timed out")
            .expect("W25Q64 verification read failed");
        if let Some(index) = buffer.iter().position(|&byte| byte != 0xff) {
            defmt::panic!(
                "W25Q64 not erased at 0x{:08x}: read 0x{:02x}",
                offset as u32 + index as u32,
                buffer[index]
            );
        }
        let verified = offset + buffer.len();
        if verified % MIB == 0 {
            info!("Verified {}/8 MiB", verified / MIB);
        }
    }

    info!("W25Q64 erase verified: all 8 MiB are 0xFF");
    pending::<()>().await;
}
