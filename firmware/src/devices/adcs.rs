use embassy_stm32::gpio::Output;
use sat_drivers::{
    coils::{CoilsDrv8833, UnusedInput},
    imu::{Bmi088Error, ImuBmi088},
    mag::{MagMmc5983, Mmc5983Error},
    sun_sensors::{SunSensorsVeml6030, Veml6030Error},
};

use crate::{
    board::{CoilsParts, Tim3PwmChannel, Tim4PwmChannel},
    config::adcs::SUN_SENSORS_ENABLED,
    resources::shared_i2c::{SharedBlockingI2cDevice, SharedI2cBuses, SharedI2cDevice},
};

pub(crate) type Magnetometer = MagMmc5983<SharedI2cDevice>;
pub(crate) type Imu = ImuBmi088<SharedI2cDevice, SharedI2cDevice>;
pub(crate) type SunSensors =
    SunSensorsVeml6030<SharedI2cDevice, SharedBlockingI2cDevice, SharedBlockingI2cDevice>;
pub(crate) type BoardCoils = CoilsDrv8833<
    Tim4PwmChannel,
    Tim4PwmChannel,
    Tim3PwmChannel,
    Tim3PwmChannel,
    Tim3PwmChannel,
    Tim3PwmChannel,
    Output<'static>,
    UnusedInput,
    UnusedInput,
>;

pub(crate) struct AdcsDevices {
    pub magnetometer: Magnetometer,
    pub imu: Imu,
    pub coils: BoardCoils,
    pub sun_sensors: Option<SunSensors>,
}

#[derive(Debug, defmt::Format)]
pub(crate) enum AdcsInitError {
    Magnetometer,
    Imu,
    SunSensor(Veml6030Error),
}

impl From<Mmc5983Error> for AdcsInitError {
    fn from(_: Mmc5983Error) -> Self {
        Self::Magnetometer
    }
}

impl From<Bmi088Error> for AdcsInitError {
    fn from(_: Bmi088Error) -> Self {
        Self::Imu
    }
}

impl From<Veml6030Error> for AdcsInitError {
    fn from(error: Veml6030Error) -> Self {
        Self::SunSensor(error)
    }
}

pub(crate) async fn init(
    i2c: &SharedI2cBuses,
    coils: CoilsParts,
) -> Result<AdcsDevices, AdcsInitError> {
    let mut delay = embassy_time::Delay;

    // These devices share one physical bus. Each driver owns a separate
    // mutex-backed handle, so transactions remain serialized.
    let magnetometer = MagMmc5983::new(i2c.bus1(), &mut delay).await?;
    let imu = ImuBmi088::new(i2c.bus1(), i2c.bus1(), &mut delay).await?;

    let sun_sensors = if SUN_SENSORS_ENABLED {
        // Two sensors share each bus. I2C2/I2C3 use a blocking-to-async adapter.
        let mut sensors = SunSensorsVeml6030::new(
            i2c.bus1(),
            i2c.bus1(),
            i2c.bus2(),
            i2c.bus2(),
            i2c.bus3(),
            i2c.bus3(),
        );
        sensors.init().await?;
        Some(sensors)
    } else {
        defmt::info!("VEML6030 initialization disabled");
        None
    };

    let CoilsParts {
        x_in1,
        x_in2,
        y_in1,
        y_in2,
        z_in1,
        z_in2,
        sleep,
    } = coils;

    let coils = CoilsDrv8833::new(
        x_in1,
        x_in2,
        y_in1,
        y_in2,
        z_in1,
        z_in2,
        Some(sleep),
        None::<UnusedInput>,
        None::<UnusedInput>,
    );

    Ok(AdcsDevices {
        magnetometer,
        imu,
        coils,
        sun_sensors,
    })
}
