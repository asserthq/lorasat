use drv8833_driver::{Breaks, MotorDriver, MotorDriverError, PwmMovement, PwmSplitDriverType};
use embedded_hal::{
    digital::{InputPin, OutputPin},
    pwm::SetDutyCycle,
};
use nalgebra::{SimdComplexField, Vector3};
use sat_core::adcs::Coils;

use crate::coils::{UnusedPwm, error::Drv8833Error};

pub struct CoilsDrv8833<XIn1, XIn2, YIn1, YIn2, ZIn1, ZIn2, Sleep, Fault1, Fault2>
where
    XIn1: SetDutyCycle,
    XIn2: SetDutyCycle,
    YIn1: SetDutyCycle,
    YIn2: SetDutyCycle,
    ZIn1: SetDutyCycle,
    ZIn2: SetDutyCycle,
    Sleep: OutputPin,
    Fault1: InputPin,
    Fault2: InputPin,
{
    drv_xy: PwmSplitDriverType<XIn1, XIn2, YIn1, YIn2, Sleep, Fault1>,
    drv_z: PwmSplitDriverType<ZIn1, ZIn2, UnusedPwm, UnusedPwm, Sleep, Fault2>,
    sleep: Option<Sleep>,
}

impl<XIn1, XIn2, YIn1, YIn2, ZIn1, ZIn2, Sleep, Fault1, Fault2>
    CoilsDrv8833<XIn1, XIn2, YIn1, YIn2, ZIn1, ZIn2, Sleep, Fault1, Fault2>
where
    XIn1: SetDutyCycle,
    XIn2: SetDutyCycle,
    YIn1: SetDutyCycle,
    YIn2: SetDutyCycle,
    ZIn1: SetDutyCycle,
    ZIn2: SetDutyCycle,
    Sleep: OutputPin,
    Fault1: InputPin,
    Fault2: InputPin,
{
    pub fn new(
        ch_x1: XIn1,
        ch_x2: XIn2,
        ch_y1: YIn1,
        ch_y2: YIn2,
        ch_z1: ZIn1,
        ch_z2: ZIn2,
        sleep: Option<Sleep>,
        fault1: Option<Fault1>,
        fault2: Option<Fault2>,
    ) -> Self {
        let drv_xy = MotorDriver::new_pwm_split(ch_x1, ch_x2, ch_y1, ch_y2, None, fault1);
        let drv_z = MotorDriver::new_pwm_split(ch_z1, ch_z2, UnusedPwm, UnusedPwm, None, fault2);
        Self {
            drv_xy,
            drv_z,
            sleep,
        }
    }

    fn level_to_percent(level: f32) -> u8 {
        (level * 100.0).simd_round().abs() as u8
    }

    fn set_x(&mut self, level: f32) -> Result<(), MotorDriverError> {
        let per = Self::level_to_percent(level);
        if level == 0.0 {
            self.drv_xy.a.coast()
        } else if level > 0.0 {
            self.drv_xy.a.forward(per)
        } else {
            self.drv_xy.a.reverse(per)
        }
    }

    fn set_y(&mut self, level: f32) -> Result<(), MotorDriverError> {
        let per = Self::level_to_percent(level);
        if level == 0.0 {
            self.drv_xy.b.coast()
        } else if level > 0.0 {
            self.drv_xy.b.forward(per)
        } else {
            self.drv_xy.b.reverse(per)
        }
    }

    fn set_z(&mut self, level: f32) -> Result<(), MotorDriverError> {
        let per = Self::level_to_percent(level);
        if level == 0.0 {
            self.drv_z.a.coast()
        } else if level > 0.0 {
            self.drv_z.a.forward(per)
        } else {
            self.drv_z.a.reverse(per)
        }
    }
}

impl<XIn1, XIn2, YIn1, YIn2, ZIn1, ZIn2, Sleep, Fault1, Fault2> Coils
    for CoilsDrv8833<XIn1, XIn2, YIn1, YIn2, ZIn1, ZIn2, Sleep, Fault1, Fault2>
where
    XIn1: SetDutyCycle,
    XIn2: SetDutyCycle,
    YIn1: SetDutyCycle,
    YIn2: SetDutyCycle,
    ZIn1: SetDutyCycle,
    ZIn2: SetDutyCycle,
    Sleep: OutputPin,
    Fault1: InputPin,
    Fault2: InputPin,
{
    type Error = Drv8833Error;

    async fn apply_pwm(&mut self, levels: Vector3<f32>) -> Result<(), Self::Error> {
        if !levels.iter().all(|x| x.is_finite() && x.abs() <= 1.0) {
            Err(Drv8833Error::LevelOutOfRange)
        } else {
            self.set_x(levels.x).map_err(|_| Drv8833Error::SetPwm(0))?;
            self.set_y(levels.y).map_err(|_| Drv8833Error::SetPwm(1))?;
            self.set_z(levels.z).map_err(|_| Drv8833Error::SetPwm(2))?;

            Ok(())
        }
    }

    async fn get_current(&mut self) -> Result<Vector3<f32>, Self::Error> {
        todo!()
    }

    fn disable(&mut self) -> Result<(), Self::Error> {
        self.sleep
            .as_mut()
            .ok_or(Drv8833Error::SleepPinMissing)?
            .set_low()
            .map_err(|_| Drv8833Error::SleepPinWrite)
    }
}

// #[cfg(test)]
// mod tests {
//     use nalgebra::Vector3;
//
//     fn valid(v: Vector3<f32>) -> bool {
//         v.iter().all(|x| {
//             x.is_finite() && *x >= -1.0 && *x <= 1.0
//         })
//     }
//
//     fn to_percent(level: f32) -> u8 {
//         (level * 100.0).round().abs() as u8
//     }
//
//     #[test]
//     fn accepts_valid_values() {
//         assert!(valid(Vector3::new(0.0, 0.5, -1.0)));
//         assert!(valid(Vector3::new(-1.0, 1.0, 0.0)));
//     }
//
//     #[test]
//     fn rejects_values_outside_range() {
//         assert!(!valid(Vector3::new(1.01, 0.0, 0.0)));
//         assert!(!valid(Vector3::new(0.0, -1.01, 0.0)));
//     }
//
//     #[test]
//     fn rejects_nan_and_infinity() {
//         assert!(!valid(Vector3::new(f32::NAN, 0.0, 0.0)));
//         assert!(!valid(Vector3::new(
//             f32::INFINITY, 0.0, 0.0
//         )));
//     }
//
//     #[test]
//     fn converts_level_to_pwm_percent() {
//         assert_eq!(to_percent(0.0), 0);
//         assert_eq!(to_percent(0.25), 25);
//         assert_eq!(to_percent(-0.25), 25);
//         assert_eq!(to_percent(1.0), 100);
//         assert_eq!(to_percent(-1.0), 100);
//     }
// }
