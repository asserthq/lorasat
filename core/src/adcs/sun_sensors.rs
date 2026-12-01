use nalgebra::Vector3;

use crate::domain::{BodyFace, body::BodyAxis};

#[derive(Debug, Clone, Copy, PartialEq, defmt::Format)]
pub struct BodyIlluminance {
    pub x_pos: f32,
    pub x_neg: f32,
    pub y_pos: f32,
    pub y_neg: f32,
    pub z_pos: f32,
    pub z_neg: f32,
}

impl BodyIlluminance {
    pub fn get(&self, face: BodyFace) -> f32 {
        match face {
            BodyFace::PositiveX => self.x_pos,
            BodyFace::NegativeX => self.x_neg,
            BodyFace::PositiveY => self.y_pos,
            BodyFace::NegativeY => self.y_neg,
            BodyFace::PositiveZ => self.z_pos,
            BodyFace::NegativeZ => self.z_neg,
        }
    }

    pub fn get_axis_diff(&self, axis: BodyAxis) -> f32 {
        match axis {
            BodyAxis::X => self.x_pos - self.x_neg,
            BodyAxis::Y => self.y_pos - self.y_neg,
            BodyAxis::Z => self.z_pos - self.z_neg,
        }
    }

    pub fn get_axis_diffs(&self) -> Vector3<f32> {
        Vector3::new(
            self.x_pos - self.x_neg,
            self.y_pos - self.y_neg,
            self.z_pos - self.z_neg,
        )
    }
}

#[allow(async_fn_in_trait)]
pub trait SunSensors {
    type Error;

    /// Возвращает освещённость каждой грани в люксах.
    async fn read(&mut self) -> Result<BodyIlluminance, Self::Error>;
}
