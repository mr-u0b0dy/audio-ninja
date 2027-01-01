// SPDX-License-Identifier: Apache-2.0

//! Arithmetic with directions, as front, left and up.

pub type Vector = [f32; 3];

pub fn dot(a: Vector, b: Vector) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: Vector, b: Vector) -> Vector {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn sub(a: Vector, b: Vector) -> Vector {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn scaled(a: Vector, by: f32) -> Vector {
    a.map(|v| v * by)
}

pub fn length(a: Vector) -> f32 {
    dot(a, a).sqrt()
}

/// `a` with a length of 1, if it has a direction at all.
pub fn unit(a: Vector) -> Option<Vector> {
    let l = length(a);
    (l.is_finite() && l > 1e-6).then(|| scaled(a, 1.0 / l))
}
