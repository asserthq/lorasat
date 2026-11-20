use embedded_hal_async::i2c::I2c;
use sat_core::{
    adcs::{BodyIlluminance, SunSensors},
    domain::BodyFace,
};
use veml6030::{SlaveAddr, Veml6030};

use super::error::Veml6030Error;

/// Six VEML6030 sensors, two on each physical I²C bus.
///
/// Each sensor owns an I²C device handle. Handles for one bus may point to the
/// same mutex-backed physical bus. Blocking buses can be used through an
/// async adapter such as `embassy_embedded_hal::adapter::BlockingAsync`.
pub struct SunSensorsVeml6030<I2C1, I2C2, I2C3> {
    x_pos: Veml6030<I2C1>,
    x_neg: Veml6030<I2C1>,
    y_pos: Veml6030<I2C2>,
    y_neg: Veml6030<I2C2>,
    z_pos: Veml6030<I2C3>,
    z_neg: Veml6030<I2C3>,
}

impl<I2C1, I2C2, I2C3> SunSensorsVeml6030<I2C1, I2C2, I2C3>
where
    I2C1: I2c,
    I2C2: I2c,
    I2C3: I2c,
{
    /// Creates sensors using the fixed board address layout:
    /// `0x10` for positive faces and `0x48` for negative faces.
    pub fn new(
        x_pos_bus: I2C1,
        x_neg_bus: I2C1,
        y_pos_bus: I2C2,
        y_neg_bus: I2C2,
        z_pos_bus: I2C3,
        z_neg_bus: I2C3,
    ) -> Self {
        Self {
            x_pos: Veml6030::new(x_pos_bus, SlaveAddr::Default),
            x_neg: Veml6030::new(x_neg_bus, SlaveAddr::Alternative(true)),
            y_pos: Veml6030::new(y_pos_bus, SlaveAddr::Default),
            y_neg: Veml6030::new(y_neg_bus, SlaveAddr::Alternative(true)),
            z_pos: Veml6030::new(z_pos_bus, SlaveAddr::Default),
            z_neg: Veml6030::new(z_neg_bus, SlaveAddr::Alternative(true)),
        }
    }

    pub async fn init(&mut self) -> Result<(), Veml6030Error> {
        enable(&mut self.x_pos, BodyFace::PositiveX).await?;
        enable(&mut self.x_neg, BodyFace::NegativeX).await?;
        enable(&mut self.y_pos, BodyFace::PositiveY).await?;
        enable(&mut self.y_neg, BodyFace::NegativeY).await?;
        enable(&mut self.z_pos, BodyFace::PositiveZ).await?;
        enable(&mut self.z_neg, BodyFace::NegativeZ).await
    }
}

impl<I2C1, I2C2, I2C3> SunSensors for SunSensorsVeml6030<I2C1, I2C2, I2C3>
where
    I2C1: I2c,
    I2C2: I2c,
    I2C3: I2c,
{
    type Error = Veml6030Error;

    async fn read(&mut self) -> Result<BodyIlluminance, Self::Error> {
        Ok(BodyIlluminance {
            x_pos: read_lux(&mut self.x_pos, BodyFace::PositiveX).await?,
            x_neg: read_lux(&mut self.x_neg, BodyFace::NegativeX).await?,
            y_pos: read_lux(&mut self.y_pos, BodyFace::PositiveY).await?,
            y_neg: read_lux(&mut self.y_neg, BodyFace::NegativeY).await?,
            z_pos: read_lux(&mut self.z_pos, BodyFace::PositiveZ).await?,
            z_neg: read_lux(&mut self.z_neg, BodyFace::NegativeZ).await?,
        })
    }
}

async fn enable<I2C: I2c>(sensor: &mut Veml6030<I2C>, face: BodyFace) -> Result<(), Veml6030Error> {
    sensor.enable().await.map_err(|_| Veml6030Error::Init(face))
}

async fn read_lux<I2C: I2c>(
    sensor: &mut Veml6030<I2C>,
    face: BodyFace,
) -> Result<f32, Veml6030Error> {
    sensor
        .read_lux()
        .await
        .map_err(|_| Veml6030Error::Read(face))
}
