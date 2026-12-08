#![no_std]
#![no_main]

use defmt::info;
use embassy_embedded_hal::adapter::BlockingAsync;
use embassy_embedded_hal::shared_bus::asynch::i2c::I2cDevice;
use embassy_executor::Spawner;
use embassy_stm32::gpio::{Level, Output, Speed};
use embassy_stm32::{
    bind_interrupts, dma,
    i2c::{self, I2c},
    peripherals,
};
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, mutex::Mutex};
use sat_core::adcs::{Imu, SunSensors};
use sat_drivers::{imu::ImuBmi088, mag::MagMmc5983, sun_sensors::SunSensorsVeml6030};

use stm32f407_lib as _;

bind_interrupts!(struct Irqs {
    I2C1_EV => i2c::EventInterruptHandler<peripherals::I2C1>;
    I2C1_ER => i2c::ErrorInterruptHandler<peripherals::I2C1>;
    DMA1_STREAM6 => dma::InterruptHandler<peripherals::DMA1_CH6>;
    DMA1_STREAM0 => dma::InterruptHandler<peripherals::DMA1_CH0>;
});

#[embassy_executor::main]
async fn main(_spawner: Spawner) -> ! {
    let p = embassy_stm32::init(Default::default());
    let _coils_sleep = Output::new(p.PC5, Level::Low, Speed::Low);

    let mut config = i2c::Config::default();
    config.scl_pullup = true;
    config.sda_pullup = true;

    let i2c1 = I2c::new(
        p.I2C1,     // Аппаратный контроллер I2C1.
        p.PB8,      // SCL — тактовая линия.
        p.PB9,      // SDA — линия данных.
        p.DMA1_CH6, // DMA для передачи.
        p.DMA1_CH0, // DMA для приёма.
        Irqs, config,
    );

    let i2c2 = I2c::new_blocking(p.I2C2, p.PB10, p.PB11, config);

    let i2c3 = I2c::new_blocking(p.I2C3, p.PA8, p.PC9, config);

    let mut delay = embassy_time::Delay;
    let bus1 = Mutex::<NoopRawMutex, _>::new(i2c1);
    let bus2 = Mutex::<NoopRawMutex, _>::new(BlockingAsync::new(i2c2));
    let bus3 = Mutex::<NoopRawMutex, _>::new(BlockingAsync::new(i2c3));

    let mag_i2c = I2cDevice::new(&bus1);
    let acc_i2c = I2cDevice::new(&bus1);
    let gyro_i2c = I2cDevice::new(&bus1);

    let mut mag = MagMmc5983::new(mag_i2c, &mut delay)
        .await
        .expect("MMC5983MA initialization failed");

    let mut imu = ImuBmi088::new(acc_i2c, gyro_i2c, &mut delay)
        .await
        .expect("BMI088 initialization failed");

    // let mut sun_sensors = SunSensorsVeml6030::new(
    //     I2cDevice::new(&bus1),
    //     I2cDevice::new(&bus1),
    //     I2cDevice::new(&bus2),
    //     I2cDevice::new(&bus2),
    //     I2cDevice::new(&bus3),
    //     I2cDevice::new(&bus3),
    // );

    // sun_sensors
    //     .init()
    //     .await
    //     .expect("Sun sensors initialization failed");

    loop {
        match mag.read().await {
            Ok(b) => {
                info!("Mag: x={} y={} z={}", b.x, b.y, b.z);
            }
            Err(error) => info!("Mmc5983ma read failed: {:?}", error),
        }

        match imu.read_sample().await {
            Ok(sample) => {
                let [x, y, z] = sample.angular_velocity_rad_s;
                info!("Gyro [rad/s]: x={} y={} z={}", x, y, z);
            }
            Err(error) => info!("BMI088 read failed: {:?}", error),
        }

        // match sun_sensors.read().await {
        //     Ok(illum) => {
        //         info!(
        //             "Lux: +X={} -X={} +Y={} -Y={} +Z={} -Z={}",
        //             illum.x_pos, illum.x_neg, illum.y_pos, illum.y_neg, illum.z_pos, illum.z_neg,
        //         );
        //     }
        //     Err(error) => info!("Sun sensors read failed: {:?}", error),
        // }

        embassy_time::Timer::after_secs(1).await;
    }
}
