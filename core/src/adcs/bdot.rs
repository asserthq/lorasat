use core::time::Duration;
use nalgebra::Vector3;

pub struct BdotAlgorithm {
    // Предыдущее измерение магнитного поля.
    // Option нужен, чтобы отличать отсутствие измерения
    // от реального вектора, равного нулю.
    prev_b: Option<Vector3<f32>>,

    // Коэффициент управления.
    gain: f32,
}

impl BdotAlgorithm {
    pub fn new(gain: f32) -> Self {
        Self { prev_b: None, gain }
    }

    pub fn reset(&mut self) {
        // Следующий вызов будет первым измерением.
        self.prev_b = None;
    }

    pub fn calc_control(&mut self, b: Vector3<f32>, dt: Duration) -> Vector3<f32> {
        let dt_s = dt.as_secs_f32();
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return Vector3::zeros();
        }

        // При первом измерении производную оценить нельзя.
        let Some(prev_b) = self.prev_b else {
            self.prev_b = Some(b);
            return Vector3::zeros();
        };

        // Оценка производной магнитного поля.
        let b_dot = (b - prev_b) / dt_s;

        // Сохраняем текущее измерение для следующего вызова.
        self.prev_b = Some(b);

        // Закон B-dot: требуемый магнитный дипольный момент.
        -self.gain * b_dot
    }
}

// #[cfg(test)]
// mod tests {
//     use super::*;
//
//     #[test]
//     fn fake_field() {
//         // Тест с вводом данных вручную, проверка функции calc_control
//         let mut bdot = BdotAlgorithm::new(1.0);
//         let measure_1 = Vector3::new(0.29, 0.03, 0.18);
//         let dt = Duration::from_secs(1);
//         let first = bdot.calc_control(measure_1, dt);
//         assert_eq!(first, Vector3::zeros());
//         let measure_2 = Vector3::new(0.35, 0.01, 0.09);
//         let second = bdot.calc_control(measure_2, dt);
//         assert!((second - Vector3::new(-0.06, 0.02, 0.09)).norm() < 1e-6);
//     }
// }
