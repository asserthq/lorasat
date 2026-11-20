use embedded_hal_async::i2c::I2c;
use sat_core::{
    adcs::{BodyIlluminance, SunSensors},
    domain::BodyFace,
};
use veml6030::{SlaveAddr, Veml6030};

use super::error::Veml6030Error;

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
        self.x_pos
            .enable()
            .await
            .map_err(|_| Veml6030Error::Init(BodyFace::PositiveX))?;
        self.x_neg
            .enable()
            .await
            .map_err(|_| Veml6030Error::Init(BodyFace::NegativeX))?;
        self.y_pos
            .enable()
            .await
            .map_err(|_| Veml6030Error::Init(BodyFace::PositiveY))?;
        self.y_neg
            .enable()
            .await
            .map_err(|_| Veml6030Error::Init(BodyFace::NegativeY))?;
        self.z_pos
            .enable()
            .await
            .map_err(|_| Veml6030Error::Init(BodyFace::PositiveZ))?;
        self.z_neg
            .enable()
            .await
            .map_err(|_| Veml6030Error::Init(BodyFace::NegativeZ))?;

        Ok(())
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
        let x_pos = self
            .x_pos
            .read_lux()
            .await
            .map_err(|_| Veml6030Error::Read(BodyFace::PositiveX))?;
        let x_neg = self
            .x_neg
            .read_lux()
            .await
            .map_err(|_| Veml6030Error::Read(BodyFace::NegativeX))?;
        let y_pos = self
            .y_pos
            .read_lux()
            .await
            .map_err(|_| Veml6030Error::Read(BodyFace::PositiveY))?;
        let y_neg = self
            .y_neg
            .read_lux()
            .await
            .map_err(|_| Veml6030Error::Read(BodyFace::NegativeY))?;
        let z_pos = self
            .z_pos
            .read_lux()
            .await
            .map_err(|_| Veml6030Error::Read(BodyFace::PositiveZ))?;
        let z_neg = self
            .z_neg
            .read_lux()
            .await
            .map_err(|_| Veml6030Error::Read(BodyFace::NegativeZ))?;

        Ok(BodyIlluminance {
            x_pos,
            x_neg,
            y_pos,
            y_neg,
            z_pos,
            z_neg,
        })
    }
}
