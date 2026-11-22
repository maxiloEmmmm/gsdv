//! 球面数学：常量、笛卡尔向量、旋转。移植自 d3-geo（ISC 许可，Copyright Mike Bostock）
//! `src/math.js`、`src/cartesian.js`、`src/rotation.js`。

pub const EPSILON: f64 = 1e-6;
pub const EPSILON2: f64 = 1e-12;
pub const PI: f64 = std::f64::consts::PI;
pub const HALF_PI: f64 = PI / 2.0;
pub const QUARTER_PI: f64 = PI / 4.0;
pub const TAU: f64 = PI * 2.0;
#[allow(dead_code)]
pub const DEGREES: f64 = 180.0 / PI;
pub const RADIANS: f64 = PI / 180.0;

/// 截断到 [-1, 1] 的 asin。
pub fn asin(x: f64) -> f64 {
    if x > 1.0 {
        HALF_PI
    } else if x < -1.0 {
        -HALF_PI
    } else {
        x.asin()
    }
}

/// 截断到 [-1, 1] 的 acos。
pub fn acos(x: f64) -> f64 {
    if x > 1.0 {
        0.0
    } else if x < -1.0 {
        PI
    } else {
        x.acos()
    }
}

/// JS `Math.sign`。
pub fn sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// 三维向量。
pub type V3 = [f64; 3];

/// 笛卡尔 → 球面（弧度）。
pub fn spherical(c: V3) -> [f64; 2] {
    [c[1].atan2(c[0]), asin(c[2])]
}

/// 球面（弧度）→ 笛卡尔。
pub fn cartesian(lambda: f64, phi: f64) -> V3 {
    let cos_phi = phi.cos();
    [cos_phi * lambda.cos(), cos_phi * lambda.sin(), phi.sin()]
}

pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn scale(v: V3, k: f64) -> V3 {
    [v[0] * k, v[1] * k, v[2] * k]
}

pub fn normalize(d: V3) -> V3 {
    let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    [d[0] / l, d[1] / l, d[2] / l]
}

/// 补偿求和（d3-array `Adder` 的简化版，Neumaier 算法）。
#[derive(Debug, Default, Clone, Copy)]
pub struct Adder {
    sum: f64,
    c: f64,
}

impl Adder {
    pub fn add(&mut self, x: f64) {
        let t = self.sum + x;
        if self.sum.abs() >= x.abs() {
            self.c += (self.sum - t) + x;
        } else {
            self.c += (x - t) + self.sum;
        }
        self.sum = t;
    }

    pub fn value(&self) -> f64 {
        self.sum + self.c
    }
}

/// 绕 φ、γ 轴的旋转参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhiGamma {
    cos_dp: f64,
    sin_dp: f64,
    cos_dg: f64,
    sin_dg: f64,
}

impl PhiGamma {
    fn new(dp: f64, dg: f64) -> Self {
        PhiGamma {
            cos_dp: dp.cos(),
            sin_dp: dp.sin(),
            cos_dg: dg.cos(),
            sin_dg: dg.sin(),
        }
    }

    fn forward(&self, lambda: f64, phi: f64) -> (f64, f64) {
        let cos_phi = phi.cos();
        let x = lambda.cos() * cos_phi;
        let y = lambda.sin() * cos_phi;
        let z = phi.sin();
        let k = z * self.cos_dp + x * self.sin_dp;
        (
            (y * self.cos_dg - k * self.sin_dg).atan2(x * self.cos_dp - z * self.sin_dp),
            asin(k * self.cos_dg + y * self.sin_dg),
        )
    }

    fn invert(&self, lambda: f64, phi: f64) -> (f64, f64) {
        let cos_phi = phi.cos();
        let x = lambda.cos() * cos_phi;
        let y = lambda.sin() * cos_phi;
        let z = phi.sin();
        let k = z * self.cos_dg - y * self.sin_dg;
        (
            (y * self.cos_dg + z * self.sin_dg).atan2(x * self.cos_dp + k * self.sin_dp),
            asin(k * self.cos_dp - x * self.sin_dp),
        )
    }
}

/// 球面旋转（d3 `rotateRadians`），角度为弧度。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Rotation {
    /// 不旋转（只把经度归一到 [-π, π]）。
    Identity,
    /// 只绕极轴。
    Lambda(f64),
    /// 只绕另外两轴。
    PhiGamma(PhiGamma),
    /// 先绕极轴、再绕另外两轴。
    Both(f64, PhiGamma),
}

fn wrap_lambda(mut lambda: f64) -> f64 {
    if lambda.abs() > PI {
        lambda -= (lambda / TAU).round() * TAU;
    }
    lambda
}

impl Rotation {
    /// 由三个旋转角（弧度）创建。
    pub fn new(dl: f64, dp: f64, dg: f64) -> Rotation {
        let dl = dl % TAU;
        let pg = dp != 0.0 || dg != 0.0;
        match (dl != 0.0, pg) {
            (true, true) => Rotation::Both(dl, PhiGamma::new(dp, dg)),
            (true, false) => Rotation::Lambda(dl),
            (false, true) => Rotation::PhiGamma(PhiGamma::new(dp, dg)),
            (false, false) => Rotation::Identity,
        }
    }

    /// 正向旋转（弧度）。
    pub fn forward(&self, lambda: f64, phi: f64) -> (f64, f64) {
        match self {
            Rotation::Identity => (wrap_lambda(lambda), phi),
            Rotation::Lambda(d) => (wrap_lambda(lambda + d), phi),
            Rotation::PhiGamma(pg) => pg.forward(lambda, phi),
            Rotation::Both(d, pg) => pg.forward(wrap_lambda(lambda + d), phi),
        }
    }

    /// 逆向旋转（弧度）。
    pub fn invert(&self, lambda: f64, phi: f64) -> (f64, f64) {
        match self {
            Rotation::Identity => (wrap_lambda(lambda), phi),
            Rotation::Lambda(d) => (wrap_lambda(lambda - d), phi),
            Rotation::PhiGamma(pg) => pg.invert(lambda, phi),
            Rotation::Both(d, pg) => {
                let (l, p) = pg.invert(lambda, phi);
                (wrap_lambda(l - d), p)
            }
        }
    }
}
