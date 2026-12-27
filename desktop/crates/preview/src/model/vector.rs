//! The little of vectors that a camera and light need.

pub type V3 = [f64; 3];
pub type F3 = [f32; 3];

macro_rules! vectors {
    ($module:ident, $number:ty) => {
        pub mod $module {
            type V = [$number; 3];

            #[inline(always)]
            pub fn dot(a: V, b: V) -> $number {
                a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
            }

            #[inline(always)]
            pub fn cross(a: V, b: V) -> V {
                [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
            }

            #[inline(always)]
            pub fn add(a: V, b: V) -> V {
                [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
            }

            #[inline(always)]
            pub fn sub(a: V, b: V) -> V {
                [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
            }

            #[inline(always)]
            pub fn scale(a: V, by: $number) -> V {
                [a[0] * by, a[1] * by, a[2] * by]
            }

            pub fn length(a: V) -> $number {
                dot(a, a).sqrt()
            }
        }
    };
}

vectors!(f64s, f64);
vectors!(f32s, f32);

/// Of length one; as it is where it has none.
#[inline(always)]
pub fn unit(a: F3) -> F3 {
    let length = f32s::length(a);
    if length > 0.0 { f32s::scale(a, 1.0 / length) } else { a }
}

pub fn narrow(a: V3) -> F3 {
    a.map(|value| value as f32)
}
