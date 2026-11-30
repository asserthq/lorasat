use nalgebra::Vector3;

const COS_LIMIT: f32 = 0.258819; // cos(75°)

pub fn antenna_orientation_safe(earth_direction: Vector3<f32>) -> bool {
    let n = earth_direction.normalize();

    n.x.abs() <= COS_LIMIT && n.y.abs() <= COS_LIMIT
}
