//! Special functions used by the probability distributions.
//!
//! Everything here targets close to full double precision. Iterative routines
//! (series and continued fractions) size their iteration budget from their
//! arguments and report non-convergence as `None` instead of returning a
//! partially converged value.

use std::f64::consts::{PI, SQRT_2};

const LN_SQRT_2PI: f64 = 0.918_938_533_204_672_8;
const FRAC_1_SQRT_PI: f64 = 0.564_189_583_547_756_3;
pub(crate) const FRAC_1_SQRT_2PI: f64 = 0.398_942_280_401_432_7;
const TINY: f64 = 1e-300;
const EPS: f64 = 1e-16;

/// Exact IEEE 754 `f64` values of `n!` for `0 <= n <= 170` (`171!` overflows `f64`).
const FACTORIAL_TABLE: [f64; 171] = [
    1.0,
    1.0,
    2.0,
    6.0,
    24.0,
    120.0,
    720.0,
    5040.0,
    40320.0,
    362_880.0,
    3_628_800.0,
    39_916_800.0,
    479_001_600.0,
    6_227_020_800.0,
    87_178_291_200.0,
    1_307_674_368_000.0,
    20_922_789_888_000.0,
    355_687_428_096_000.0,
    6_402_373_705_728_000.0,
    1.216_451_004_088_32e17,
    2.432_902_008_176_64e18,
    5.109_094_217_170_944e19,
    1.124_000_727_777_607_7e21,
    2.585_201_673_888_498e22,
    6.204_484_017_332_394e23,
    1.551_121_004_333_098_6e25,
    4.032_914_611_266_056_5e26,
    1.088_886_945_041_835_2e28,
    3.048_883_446_117_138_7e29,
    8.841_761_993_739_702e30,
    2.652_528_598_121_910_7e32,
    8.222_838_654_177_922e33,
    2.631_308_369_336_935e35,
    8.683_317_618_811_886e36,
    2.952_327_990_396_041_6e38,
    1.033_314_796_638_614_5e40,
    3.719_933_267_899_012_5e41,
    1.376_375_309_122_634_6e43,
    5.230_226_174_666_011e44,
    2.039_788_208_119_744_4e46,
    8.159_152_832_478_977e47,
    3.345_252_661_316_381e49,
    1.405_006_117_752_88e51,
    6.041_526_306_337_383e52,
    2.658_271_574_788_449e54,
    1.196_222_208_654_801_9e56,
    5.502_622_159_812_089e57,
    2.586_232_415_111_681_8e59,
    1.241_391_559_253_607_3e61,
    6.082_818_640_342_675e62,
    3.041_409_320_171_337_6e64,
    1.551_118_753_287_382_2e66,
    8.065_817_517_094_388e67,
    4.274_883_284_060_025_5e69,
    2.308_436_973_392_414e71,
    1.269_640_335_365_827_6e73,
    7.109_985_878_048_635e74,
    4.052_691_950_487_721_4e76,
    2.350_561_331_282_878_5e78,
    1.386_831_185_456_898_4e80,
    8.320_987_112_741_39e81,
    5.075_802_138_772_248e83,
    3.146_997_326_038_794e85,
    1.982_608_315_404_44e87,
    1.268_869_321_858_841_7e89,
    8.247_650_592_082_472e90,
    5.443_449_390_774_431e92,
    3.647_111_091_818_868e94,
    2.480_035_542_436_830_5e96,
    1.711_224_524_281_413e98,
    1.197_857_166_996_989_2e100,
    8.504_785_885_678_623e101,
    6.123_445_837_688_608_5e103,
    4.470_115_461_512_684_4e105,
    3.307_885_441_519_386e107,
    2.480_914_081_139_54e109,
    1.885_494_701_666_050_4e111,
    1.451_830_920_282_858_7e113,
    1.132_428_117_820_629_7e115,
    8.946_182_130_782_976e116,
    7.156_945_704_626_381e118,
    5.797_126_020_747_368e120,
    4.753_643_337_012_842e122,
    3.945_523_969_720_659e124,
    3.314_240_134_565_353e126,
    2.817_104_114_380_55e128,
    2.422_709_538_367_273_4e130,
    2.107_757_298_379_528e132,
    1.854_826_422_573_984_4e134,
    1.650_795_516_090_846e136,
    1.485_715_964_481_761_5e138,
    1.352_001_527_678_403e140,
    1.243_841_405_464_130_8e142,
    1.156_772_507_081_641_6e144,
    1.087_366_156_656_743e146,
    1.032_997_848_823_906e148,
    9.916_779_348_709_496e149,
    9.619_275_968_248_212e151,
    9.426_890_448_883_248e153,
    9.332_621_544_394_415e155,
    9.332_621_544_394_415e157,
    9.425_947_759_838_36e159,
    9.614_466_715_035_127e161,
    9.902_900_716_486_18e163,
    1.029_901_674_514_562_8e166,
    1.081_396_758_240_291e168,
    1.146_280_563_734_708_4e170,
    1.226_520_203_196_138e172,
    1.324_641_819_451_829e174,
    1.443_859_583_202_493_7e176,
    1.588_245_541_522_743e178,
    1.762_952_551_090_244_6e180,
    1.974_506_857_221_074e182,
    2.231_192_748_659_813_8e184,
    2.543_559_733_472_187_7e186,
    2.925_093_693_493_016e188,
    3.393_108_684_451_898e190,
    3.969_937_160_808_721e192,
    4.684_525_849_754_291e194,
    5.574_585_761_207_606e196,
    6.689_502_913_449_127e198,
    8.094_298_525_273_444e200,
    9.875_044_200_833_601e202,
    1.214_630_436_702_533e205,
    1.506_141_741_511_141e207,
    1.882_677_176_888_926e209,
    2.372_173_242_880_047e211,
    3.012_660_018_457_659_4e213,
    3.856_204_823_625_804e215,
    4.974_504_222_477_287e217,
    6.466_855_489_220_474e219,
    8.471_580_690_878_82e221,
    1.118_248_651_196_004_3e224,
    1.487_270_706_090_685_7e226,
    1.992_942_746_161_518_8e228,
    2.690_472_707_318_050_4e230,
    3.659_042_881_952_549e232,
    5.012_888_748_274_992e234,
    6.917_786_472_619_489e236,
    9.615_723_196_941_089e238,
    1.346_201_247_571_752_6e241,
    1.898_143_759_076_171e243,
    2.695_364_137_888_163e245,
    3.854_370_717_180_073e247,
    5.550_293_832_739_304_4e249,
    8.047_926_057_471_992e251,
    1.174_997_204_390_910_7e254,
    1.727_245_890_454_639e256,
    2.556_323_917_872_865_4e258,
    3.808_922_637_630_57e260,
    5.713_383_956_445_855e262,
    8.627_209_774_233_24e264,
    1.311_335_885_683_452_4e267,
    2.006_343_905_095_682_3e269,
    3.089_769_613_847_350_8e271,
    4.789_142_901_463_394e273,
    7.471_062_926_282_894e275,
    1.172_956_879_426_414_5e278,
    1.853_271_869_493_735e280,
    2.946_702_272_495_038_4e282,
    4.714_723_635_992_061_6e284,
    7.590_705_053_947_219e286,
    1.229_694_218_739_449_4e289,
    2.004_401_576_545_302_6e291,
    3.287_218_585_534_296e293,
    5.423_910_666_131_589e295,
    9.003_691_705_778_438e297,
    1.503_616_514_864_999e300,
    2.526_075_744_973_198_4e302,
    4.269_068_009_004_705e304,
    7.257_415_615_307_999e306,
];

/// n! as f64: 1 for n = 0, `inf` once the result overflows.
#[must_use]
pub fn factorial(n: u64) -> f64 {
    if n > 170 {
        f64::INFINITY
    } else {
        FACTORIAL_TABLE[n as usize]
    }
}

// Error function (Cody 1969 rational Chebyshev approximations, SPECFUN CALERF)

/// Evaluates `erf(x)` for `|x| <= 0.46875`.
fn erf_small(x: f64) -> f64 {
    const P: [f64; 5] = [
        3.161_123_743_870_565_6,
        1.138_641_541_510_501_6e2,
        3.774_852_376_853_020_2e2,
        3.209_377_589_138_469_5e3,
        1.857_777_061_846_031_5e-1,
    ];
    const Q: [f64; 4] = [
        2.360_129_095_234_412e1,
        2.440_246_379_344_441_7e2,
        1.282_616_526_077_372_3e3,
        2.844_236_833_439_170_6e3,
    ];
    let x2 = x * x;
    let mut num = P[4] * x2;
    let mut den = x2;
    for i in 0..3 {
        num = (num + P[i]) * x2;
        den = (den + Q[i]) * x2;
    }
    x * (num + P[3]) / (den + Q[3])
}

/// Evaluates `erfc(y)` for `y > 0.46875` using Cody's rational approximations and exact 26-bit
/// mantissa splitting for `exp(-y²)`.
fn erfc_pos(y: f64) -> f64 {
    if y <= 4.0 {
        const P: [f64; 9] = [
            5.641_884_969_886_701e-1,
            8.883_149_794_388_376,
            6.611_919_063_714_163e1,
            2.986_351_381_974_001_3e2,
            8.819_522_212_417_691e2,
            1.712_047_612_634_070_6e3,
            2.051_078_377_826_071_5e3,
            1.230_339_354_797_997_2e3,
            2.153_115_354_744_038_5e-8,
        ];
        const Q: [f64; 8] = [
            1.574_492_611_070_983_5e1,
            1.176_939_508_913_125e2,
            5.371_811_018_620_098_5e2,
            1.621_389_574_566_690_2e3,
            3.290_799_235_733_459_6e3,
            4.362_619_090_143_247e3,
            3.439_367_674_143_721_6e3,
            1.230_339_354_803_749_4e3,
        ];
        let mut num = P[8] * y;
        let mut den = y;
        for i in 0..7 {
            num = (num + P[i]) * y;
            den = (den + Q[i]) * y;
        }
        let res = (num + P[7]) / (den + Q[7]);
        let y_hi = f64::from_bits(y.to_bits() & !0x07ff_ffff);
        res * (-y_hi * y_hi).exp() * (-(y - y_hi) * (y + y_hi)).exp()
    } else if y <= 27.3 {
        const P: [f64; 6] = [
            3.053_266_349_612_323_4e-1,
            3.603_448_999_498_044_4e-1,
            1.257_817_261_112_292_5e-1,
            1.608_378_514_874_227_7e-2,
            6.587_491_615_298_378e-4,
            1.631_538_713_730_209_8e-2,
        ];
        const Q: [f64; 5] = [
            2.568_520_192_289_822_4,
            1.872_952_849_923_460_5,
            5.279_051_029_514_284e-1,
            6.051_834_131_244_132e-2,
            2.335_204_976_268_692e-3,
        ];
        let z = 1.0 / (y * y);
        let mut num = P[5] * z;
        let mut den = z;
        for i in 0..4 {
            num = (num + P[i]) * z;
            den = (den + Q[i]) * z;
        }
        let res = (FRAC_1_SQRT_PI - z * (num + P[4]) / (den + Q[4])) / y;
        let y_hi = f64::from_bits(y.to_bits() & !0x07ff_ffff);
        let tail = res * (-(y - y_hi) * (y + y_hi)).exp();
        if y <= 26.5 {
            tail * (-y_hi * y_hi).exp()
        } else {
            let e = (-0.5 * y_hi * y_hi).exp();
            (tail * e) * e
        }
    } else {
        0.0
    }
}

/// Error function, accurate to a few ulps across the full range.
#[allow(dead_code)]
#[must_use]
pub fn erf(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    if x.is_infinite() {
        return x.signum();
    }
    let y = x.abs();
    if y <= 0.46875 {
        erf_small(x)
    } else {
        let r = erfc_pos(y);
        if x >= 0.0 { 1.0 - r } else { r - 1.0 }
    }
}

/// Complementary error function `1 - erf(x)`, accurate in the far tail.
#[must_use]
pub fn erfc(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    if x.is_infinite() {
        return if x > 0.0 { 0.0 } else { 2.0 };
    }
    let y = x.abs();
    if y <= 0.46875 {
        1.0 - erf_small(x)
    } else {
        let r = erfc_pos(y);
        if x >= 0.0 { r } else { 2.0 - r }
    }
}

/// Standard normal CDF Φ(z), computed via `erfc` so both tails keep relative precision.
#[must_use]
pub fn norm_cdf(z: f64) -> f64 {
    0.5 * erfc(-z / SQRT_2)
}

/// Standard normal survival function `1 - Φ(z)`.
#[must_use]
pub fn norm_sf(z: f64) -> f64 {
    0.5 * erfc(z / SQRT_2)
}

/// Standard normal density, using exact 26-bit mantissa splitting so extreme tails stay
/// accurate to ~1 ULP.
#[must_use]
pub fn norm_pdf(z: f64) -> f64 {
    let y = z.abs();
    if y > 39.0 {
        return 0.0;
    }
    let y_hi = f64::from_bits(y.to_bits() & !0x07ff_ffff);
    let tail = (-0.5 * (y - y_hi) * (y + y_hi)).exp() * FRAC_1_SQRT_2PI;
    if y <= 37.5 {
        (-0.5 * y_hi * y_hi).exp() * tail
    } else {
        let e = (-0.25 * y_hi * y_hi).exp();
        (tail * e) * e
    }
}

/// Inverse of the lower-tail normal CDF for `q ≤ 0.5` (result ≤ 0).
fn norm_ppf_lower(q: f64) -> f64 {
    // Acklam's rational approximation (relative error ~1.15e-9) ...
    const A: [f64; 6] = [
        -3.969_683_028_665_376e1,
        2.209_460_984_245_205e2,
        -2.759_285_104_469_687e2,
        1.383_577_518_672_69e2,
        -3.066_479_806_614_716e1,
        2.506_628_277_459_239,
    ];
    const B: [f64; 5] = [
        -5.447_609_879_822_406e1,
        1.615_858_368_580_409e2,
        -1.556_989_798_598_866e2,
        6.680_131_188_771_972e1,
        -1.328_068_155_288_572e1,
    ];
    const C: [f64; 6] = [
        -7.784_894_002_430_293e-3,
        -3.223_964_580_411_365e-1,
        -2.400_758_277_161_838,
        -2.549_732_539_343_734,
        4.374_664_141_464_968,
        2.938_163_982_698_783,
    ];
    const D: [f64; 4] = [
        7.784_695_709_041_462e-3,
        3.224_671_290_700_398e-1,
        2.445_134_137_142_996,
        3.754_408_661_907_416,
    ];
    let mut x = if q < 0.02425 {
        let r = (-2.0 * q.ln()).sqrt();
        (((((C[0] * r + C[1]) * r + C[2]) * r + C[3]) * r + C[4]) * r + C[5])
            / ((((D[0] * r + D[1]) * r + D[2]) * r + D[3]) * r + 1.0)
    } else {
        let s = q - 0.5;
        let r = s * s;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * s
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    };
    // ... refined to full precision with Halley steps against the accurate CDF.
    for _ in 0..3 {
        let pdf = norm_pdf(x);
        if pdf == 0.0 {
            break;
        }
        let u = (norm_cdf(x) - q) / pdf;
        let step = u / (1.0 + 0.5 * x * u);
        x -= step;
        if step.abs() <= 1e-15 * x.abs() {
            break;
        }
    }
    x
}

/// Inverse standard normal CDF (quantile function). Valid for `0 < p < 1`.
#[must_use]
pub fn norm_ppf(p: f64) -> f64 {
    if !(0.0..=1.0).contains(&p) {
        return f64::NAN;
    }
    if p == 0.0 {
        return f64::NEG_INFINITY;
    }
    if p == 1.0 {
        return f64::INFINITY;
    }
    if p <= 0.5 {
        norm_ppf_lower(p)
    } else {
        // 1 - p is exact for p ≥ 0.5 (Sterbenz), so the upper tail keeps full precision.
        -norm_ppf_lower(1.0 - p)
    }
}

// Gamma function family

/// Stirling-series correction `ln Γ(x) - [(x - ½) ln x - x + ½ ln 2π]`, for x ≥ 10
/// (seven terms; the truncation error is below 1e-16 there).
fn stirling_correction(x: f64) -> f64 {
    const C: [f64; 7] = [
        1.0 / 12.0,
        -1.0 / 360.0,
        1.0 / 1260.0,
        -1.0 / 1680.0,
        1.0 / 1188.0,
        -691.0 / 360_360.0,
        1.0 / 156.0,
    ];
    let inv_x2 = 1.0 / (x * x);
    C.iter().rev().fold(0.0, |acc, &c| acc * inv_x2 + c) / x
}

/// Natural log of |Γ(x)|. Returns `inf` at the poles (0, -1, -2, …) and `+∞`, `NaN` at `-∞`.
#[must_use]
pub fn lgamma(x: f64) -> f64 {
    if x.is_nan() || x == f64::NEG_INFINITY {
        return f64::NAN;
    }
    if x == f64::INFINITY {
        return f64::INFINITY;
    }
    if x <= 0.0 && x == x.floor() {
        return f64::INFINITY;
    }
    if x < 0.5 {
        // Reflection: Γ(x)Γ(1-x) = π / sin(πx), reducing x modulo 1 to preserve precision
        // for large negative non-integers.
        let r = (x - x.round()).abs();
        return PI.ln() - (PI * r).sin().ln() - lgamma(1.0 - x);
    }
    if x >= 10.0 {
        return (x - 0.5) * x.ln() - x + LN_SQRT_2PI + stirling_correction(x);
    }
    const P: [f64; 8] = [
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    let z = x - 1.0;
    let mut base = 0.999_999_999_999_809_9;
    for (i, &val) in P.iter().enumerate() {
        base += val / (z + (i + 1) as f64);
    }
    let t = z + 7.5;
    LN_SQRT_2PI + (z + 0.5) * t.ln() - t + base.ln()
}

/// `ln(1 + u) - u`, accurate to `< 2 ULP` for all `u > -1` without cancellation.
fn log1pmx(u: f64) -> f64 {
    if (-0.35..=0.5).contains(&u) {
        // ln(1 + u) - u = -u*v + 2 * v^3 * Σ_{k>=1} v^{2(k-1)} / (2k + 1), v = u / (2 + u).
        let v = u / (2.0 + u);
        let v2 = v * v;
        const INV_ODD: [f64; 12] = [
            1.0 / 3.0,
            1.0 / 5.0,
            1.0 / 7.0,
            1.0 / 9.0,
            1.0 / 11.0,
            1.0 / 13.0,
            1.0 / 15.0,
            1.0 / 17.0,
            1.0 / 19.0,
            1.0 / 21.0,
            1.0 / 23.0,
            1.0 / 25.0,
        ];
        let s = INV_ODD.iter().rev().fold(0.0, |acc, &c| acc * v2 + c);
        -u * v + 2.0 * v * v2 * s
    } else {
        u.ln_1p() - u
    }
}

/// Evaluates `ln(x / x0) - dev` where `x / x0 = 1 + dev`, avoiding cancellation near `dev = 0`
/// and rounding of `1 + dev` to `0` when `x << x0`.
fn log_ratio_minus_dev(x: f64, x0: f64, dev: f64) -> f64 {
    if dev.abs() <= 0.5 {
        log1pmx(dev)
    } else {
        (x.ln() - x0.ln()) - dev
    }
}

/// `ln(x^a e^{-x} / Γ(a))`, the common prefactor of the incomplete gamma functions.
pub(crate) fn gamma_log_prefactor(a: f64, x: f64) -> f64 {
    if a >= 10.0 {
        // Avoids cancelling the huge `a ln x`, `x`, and `ln Γ(a)` terms against each other,
        // and avoids `(x - a) / a` rounding to `-1` when `x << a`.
        a * log_ratio_minus_dev(x, a, (x - a) / a) + 0.5 * (a / (2.0 * PI)).ln()
            - stirling_correction(a)
    } else {
        a * x.ln() - x - lgamma(a)
    }
}

fn iteration_budget(scale: f64) -> u64 {
    // Convergent cases need far fewer iterations than this even at scale 1e15; the cap only
    // bounds hopeless inputs (such as `fcdf(1e30, 1e30, 1)`) before reporting failure.
    (500.0 + 50.0 * scale.max(0.0).sqrt()).min(1e7) as u64
}

/// Series for P(a, x), used when x < a + 1. Factors out `1/a` into `Γ(a + 1)` so subnormal
/// shapes `a` never overflow `1.0 / a`.
fn gamma_p_series(a: f64, x: f64) -> Option<f64> {
    let mut ap = a;
    let mut sum = 1.0;
    let mut del = 1.0;
    for _ in 0..iteration_budget(a.max(x)) {
        ap += 1.0;
        del *= x / ap;
        sum += del;
        if del.abs() < sum.abs() * EPS {
            let log_pref = if a >= 10.0 {
                gamma_log_prefactor(a, x) - a.ln()
            } else {
                a * x.ln() - x - lgamma(a + 1.0)
            };
            return Some((log_pref + sum.ln()).exp());
        }
    }
    None
}

/// Continued fraction for Q(a, x), used when x ≥ a + 1.
fn gamma_q_cf(a: f64, x: f64) -> Option<f64> {
    let mut b = x + 1.0 - a;
    let mut c = 1.0 / TINY;
    let mut d = 1.0 / b;
    let mut h = d;
    for i in 1..iteration_budget(a.max(x)) {
        let i = i as f64;
        let an = -i * (i - a);
        b += 2.0;
        d = an * d + b;
        if d.abs() < TINY {
            d = TINY;
        }
        c = b + an / c;
        if c.abs() < TINY {
            c = TINY;
        }
        d = 1.0 / d;
        let del = d * c;
        h *= del;
        if (del - 1.0).abs() < EPS {
            return Some(gamma_log_prefactor(a, x).exp() * h);
        }
    }
    None
}

/// Shape above which the incomplete gamma functions use Temme's uniform asymptotic expansion
/// (with `c0..c3`, truncation error is `< 1e-16` at `a = 1e4`).
const TEMME_THRESHOLD: f64 = 1e4;

fn horner(coeffs: &[f64], x: f64) -> f64 {
    coeffs.iter().rev().fold(0.0, |acc, &c| acc * x + c)
}

/// Temme's uniform asymptotic expansion for `(P(a, x), Q(a, x))`, accurate to full `f64`
/// precision for `a >= 1e4`:
/// `Q = ½·erfc(η·√(a/2)) + e^{−aη²/2} / (√(2πa)·Γ*(a)) · (c₀(η) + c₁(η)/a + c₂(η)/a² + c₃(η)/a³)`.
/// For `a >= 1e4`, every non-underflowing point satisfies `|η| <= 0.39`, where the power series
/// in `η` converge to `< 1e-17` with zero `0/0` cancellation.
fn gamma_pq_temme(a: f64, x: f64) -> (f64, f64) {
    const C0: [f64; 18] = [
        -0.333_333_333_333_333_3,
        0.083_333_333_333_333_33,
        -0.014_814_814_814_814_815,
        0.001_157_407_407_407_407_3,
        0.000_352_733_686_067_019_4,
        -0.000_178_755_144_032_921_8,
        3.919_263_178_522_438e-5,
        -2.185_448_510_679_992e-6,
        -1.854_062_210_715_16e-6,
        8.296_711_340_953_087e-7,
        -1.766_595_273_682_607_8e-7,
        6.707_853_543_401_498e-9,
        1.026_180_978_424_030_9e-8,
        -4.382_036_018_453_353e-9,
        9.147_699_582_236_79e-10,
        -2.551_419_399_494_624_8e-11,
        -5.830_772_132_550_426e-11,
        2.436_194_802_066_741_5e-11,
    ];
    const C1: [f64; 14] = [
        -0.029_629_629_629_629_63,
        0.003_472_222_222_222_222,
        0.001_410_934_744_268_077_7,
        -0.000_893_775_720_164_609,
        0.000_235_155_790_711_346_27,
        -1.529_813_957_475_994_4e-5,
        -1.483_249_768_572_128e-5,
        7.467_040_206_857_778e-6,
        -1.766_595_273_682_608e-6,
        7.378_638_897_741_648e-8,
        1.231_417_174_108_837e-7,
        -5.696_646_823_989_359e-8,
        1.280_677_941_513_150_7e-8,
        -3.827_129_099_241_937_6e-10,
    ];
    const C2: [f64; 10] = [
        0.002_821_869_488_536_155_4,
        -0.002_681_327_160_493_827_3,
        0.000_940_623_162_845_385_1,
        -7.649_069_787_379_973e-5,
        -8.899_498_611_432_768e-5,
        5.226_928_144_800_444e-5,
        -1.413_276_218_946_086_4e-5,
        6.640_775_007_967_483e-7,
        1.231_417_174_108_837e-6,
        -6.266_311_506_388_295e-7,
    ];
    const C3: [f64; 6] = [
        0.001_881_246_325_690_770_2,
        -0.000_229_472_093_621_399_17,
        -0.000_355_979_944_457_310_7,
        0.000_261_346_407_240_022_2,
        -8.479_657_313_676_519e-5,
        4.648_542_505_577_238_5e-6,
    ];

    let u = (x - a) / a;
    let half_eta2 = -log1pmx(u); // u − ln(1 + u) ≥ 0
    let a_half_eta2 = a * half_eta2;
    if a_half_eta2 > 750.0 {
        return if u > 0.0 { (1.0, 0.0) } else { (0.0, 1.0) };
    }
    let eta = (2.0 * half_eta2).sqrt().copysign(u);
    let inv_a = 1.0 / a;
    let series = ((horner(&C3, eta) * inv_a + horner(&C2, eta)) * inv_a + horner(&C1, eta)) * inv_a
        + horner(&C0, eta);
    let r = (-a_half_eta2 - stirling_correction(a)).exp() * (FRAC_1_SQRT_2PI / a.sqrt()) * series;
    let s = a_half_eta2.sqrt().copysign(u);
    (
        (0.5 * erfc(-s) - r).clamp(0.0, 1.0),
        (0.5 * erfc(s) + r).clamp(0.0, 1.0),
    )
}

/// Regularized lower incomplete gamma P(a, x). `None` if the expansion fails to converge.
#[must_use]
pub fn gamma_p(a: f64, x: f64) -> Option<f64> {
    if !a.is_finite() || a <= 0.0 || x.is_nan() {
        return None;
    }
    if x <= 0.0 {
        return Some(0.0);
    }
    if x.is_infinite() {
        return Some(1.0);
    }
    if a >= TEMME_THRESHOLD {
        return Some(gamma_pq_temme(a, x).0);
    }
    if x < a + 1.0 {
        gamma_p_series(a, x)
    } else {
        gamma_q_cf(a, x).map(|q| 1.0 - q)
    }
}

/// Regularized upper incomplete gamma Q(a, x) = 1 - P(a, x), accurate in the upper tail.
#[must_use]
pub fn gamma_q(a: f64, x: f64) -> Option<f64> {
    if !a.is_finite() || a <= 0.0 || x.is_nan() {
        return None;
    }
    if x <= 0.0 {
        return Some(1.0);
    }
    if x.is_infinite() {
        return Some(0.0);
    }
    if a >= TEMME_THRESHOLD {
        return Some(gamma_pq_temme(a, x).1);
    }
    if x < a + 1.0 {
        gamma_p_series(a, x).map(|p| 1.0 - p)
    } else {
        gamma_q_cf(a, x)
    }
}

// Beta function family

/// `ln(x^a y^b / B(a, b))` with `y = 1 - x`, the prefactor of the incomplete beta continued
/// fraction. Taking `y` separately lets callers pass an exactly computed complement.
pub(crate) fn beta_log_prefactor(a: f64, b: f64, x: f64, y: f64) -> f64 {
    if a >= 10.0 && b >= 10.0 {
        // Expansion around x0 = a / (a + b), keeping the `(a, b)` factor overflow-safe.
        let ab = a + b;
        let (x0, y0, log_ab_factor, ab_stirl) = if ab.is_finite() {
            (
                a / ab,
                b / ab,
                (a / (2.0 * PI) * (b / ab)).ln(),
                stirling_correction(ab),
            )
        } else {
            let ha = 0.5 * a;
            let hb = 0.5 * b;
            let hab = ha + hb;
            (ha / hab, hb / hab, (a / (2.0 * PI) * (hb / hab)).ln(), 0.0)
        };
        // x - x0 = (x*b - y*a) / (a + b), so (x - x0)/x0 = num / a and -(x - x0)/y0 = -num / b.
        let num = x.mul_add(b, -(y * a));
        a * log_ratio_minus_dev(x, x0, num / a)
            + b * log_ratio_minus_dev(y, y0, -num / b)
            + 0.5 * log_ab_factor
            - stirling_correction(a)
            - stirling_correction(b)
            + ab_stirl
    } else {
        let ln_x = if x <= 0.5 { x.ln() } else { (-y).ln_1p() };
        let ln_y = if y <= 0.5 { y.ln() } else { (-x).ln_1p() };
        a * ln_x + b * ln_y - ln_beta(a, b)
    }
}

/// ln B(a, b).
#[must_use]
pub fn ln_beta(a: f64, b: f64) -> f64 {
    let (small, big) = if a < b { (a, b) } else { (b, a) };
    if big >= 10.0 {
        // ln Γ(big) − ln Γ(big + small) via Stirling, avoiding the cancellation of two huge
        // log-gamma values: −(big − ½)·ln(1 + small/big) − small·ln(big + small) + small.
        let diff = -(big - 0.5) * (small / big).ln_1p() - small * (big + small).ln()
            + small
            + stirling_correction(big)
            - stirling_correction(big + small);
        lgamma(small) + diff
    } else {
        lgamma(a) + lgamma(b) - lgamma(a + b)
    }
}

/// Continued fraction for the incomplete beta (Numerical Recipes `betacf`), modified Lentz.
fn beta_cf(a: f64, b: f64, x: f64) -> Option<f64> {
    let qab = a + b;
    let qap = a + 1.0;
    let qam = a - 1.0;
    let mut c = 1.0;
    let mut d = if qab.is_finite() {
        1.0 - (qab / qap) * x
    } else {
        1.0 - (1.0 + b / a) * x
    };
    if d.abs() < TINY {
        d = TINY;
    }
    d = 1.0 / d;
    let mut h = d;
    // Above 9e15 (~2^53), `a + 2.0 == a` so non-convergent near-mean inputs stall with frozen
    // coefficients; cap iterations so hopeless cases fail fast instead of spinning.
    let budget = if a >= 9e15 {
        2048
    } else {
        iteration_budget(a.max(b))
    };
    for m in 1..budget {
        let m = m as f64;
        let m2 = 2.0 * m;
        let aa = m * ((b - m) / (qam + m2)) * (x / (a + m2));
        d = 1.0 + aa * d;
        if d.abs() < TINY {
            d = TINY;
        }
        c = 1.0 + aa / c;
        if c.abs() < TINY {
            c = TINY;
        }
        d = 1.0 / d;
        h *= d * c;
        let aa = if qab.is_finite() {
            ((a + m) / (a + m2)) * ((qab + m) / (qap + m2)) * (-x)
        } else {
            ((a + m) / (a + m2)) * (1.0 + (b + m) / (qap + m2)) * (-x)
        };
        d = 1.0 + aa * d;
        if d.abs() < TINY {
            d = TINY;
        }
        c = 1.0 + aa / c;
        if c.abs() < TINY {
            c = TINY;
        }
        d = 1.0 / d;
        let del = d * c;
        h *= del;
        if (del - 1.0).abs() < EPS {
            return Some(h);
        }
    }
    None
}

/// Uniform Temme asymptotic expansion for `I_x(a, b)` when `min(a, b)` is large (`>= 1e5` and
/// `< 9e15`, with finite `a + b`). Achieves `~1e-14..1e-16` relative accuracy in O(1) time.
fn beta_inc_temme(a: f64, b: f64, x: f64, y: f64) -> f64 {
    let ab = a + b;
    let x0 = a / ab;
    let y0 = b / ab;
    let num = x.mul_add(b, -(y * a));
    let half_u2 =
        -(a * log_ratio_minus_dev(x, x0, num / a) + b * log_ratio_minus_dev(y, y0, -num / b));
    if half_u2 > 750.0 {
        return if num > 0.0 { 1.0 } else { 0.0 };
    }
    let u = (2.0 * half_u2).sqrt().copysign(num);
    let m_eff = if a <= b { a * y0 } else { b * x0 };
    let s = 1.0 / m_eff.sqrt();
    let eta = s * u;
    let q = y0 - x0;
    let xy = x0 * y0;

    // Solve `t_w * t_w'(eta) = eta * (1 + q*t_w - xy*t_w^2)` as `t_w = Σ_{k>=1} a_k eta^k`.
    const M: usize = 16;
    let mut ak = [0.0_f64; M + 1];
    ak[1] = 1.0;
    for m in 2..=M {
        let mut rest = 0.0;
        for j in 2..m {
            rest += (j as f64) * ak[j] * ak[m + 1 - j];
        }
        let mut sq = 0.0;
        for j in 1..(m - 1) {
            sq += ak[j] * ak[m - 1 - j];
        }
        ak[m] = (q * ak[m - 1] - xy * sq - rest) / ((m + 1) as f64);
    }

    // Invert `t_w / eta` to get `1 / t_w - 1 / eta = Σ_{k>=0} b_{k+1} eta^k`.
    let mut bk = [0.0_f64; M];
    bk[0] = 1.0;
    for k in 1..M {
        let mut acc = 0.0;
        for j in 1..=k {
            acc += ak[j + 1] * bk[k - j];
        }
        bk[k] = -acc;
    }

    let mut g0 = [0.0_f64; M - 1];
    for k in 0..(M - 1) {
        g0[k] = bk[k + 1];
    }
    let mut g1 = [0.0_f64; M - 3];
    for k in 0..(M - 3) {
        g1[k] = ((k + 2) as f64) * g0[k + 2];
    }
    let mut g2 = [0.0_f64; M - 5];
    for k in 0..(M - 5) {
        g2[k] = ((k + 2) as f64) * g1[k + 2];
    }

    let s2 = s * s;
    let g_sum = s * (horner(&g0, eta) + s2 * (horner(&g1, eta) + s2 * horner(&g2, eta)));
    let stirl_beta = stirling_correction(a) + stirling_correction(b) - stirling_correction(ab);
    let r = (-half_u2 - stirl_beta).exp() * FRAC_1_SQRT_2PI * g_sum;
    (0.5 * erfc(-u / SQRT_2) - r).clamp(0.0, 1.0)
}

/// `I_x(a, b)` given both `x` and `y = 1 - x`. Supplying an exactly computed `y` (such as
/// `t²/(ν + t²)` for Student's t, or `p` for the binomial) avoids the rounding of `1 - x`,
/// which matters when a or b is large.
#[must_use]
pub fn beta_inc_xy(a: f64, b: f64, x: f64, y: f64) -> Option<f64> {
    if !a.is_finite() || a <= 0.0 || !b.is_finite() || b <= 0.0 || x.is_nan() || y.is_nan() {
        return None;
    }
    if x <= 0.0 {
        return Some(0.0);
    }
    if y <= 0.0 {
        return Some(1.0);
    }
    let min_ab = a.min(b);
    if min_ab >= 1e5 && min_ab < 9e15 && (a + b).is_finite() {
        return Some(beta_inc_temme(a, b, x, y));
    }
    if x < (a + 1.0) / (a + b + 2.0) {
        let front = beta_log_prefactor(a, b, x, y).exp();
        beta_cf(a, b, x).map(|h| front * h / a)
    } else {
        let front = beta_log_prefactor(b, a, y, x).exp();
        beta_cf(b, a, y).map(|h| 1.0 - front * h / b)
    }
}

// Saddle-point (Loader) machinery for discrete pmfs

/// Exact Loader (2000) Stirling-error values `stirlerr(n)` for integer `n = 1..=15`.
const STIRLERR_TABLE: [f64; 16] = [
    0.0,
    0.081_061_466_795_327_26,
    0.041_340_695_955_409_3,
    0.027_677_925_684_998_34,
    0.020_790_672_103_765_093,
    0.016_644_691_189_821_193,
    0.013_876_128_823_070_748,
    0.011_896_709_945_891_77,
    0.010_411_265_261_972_096,
    0.009_255_462_182_712_733,
    0.008_330_563_433_362_87,
    0.007_573_675_487_951_841,
    0.006_942_840_107_209_53,
    0.006_408_994_188_004_207,
    0.005_951_370_112_758_847_5,
    0.005_554_733_551_962_801,
];

/// `ln(n!) - [(n + ½) ln n - n + ½ ln 2π]` for n > 0.
///
/// Integer `n ∈ 1..=15` uses an O(1) table lookup; non-integer `n < 15` uses the exact
/// recurrence `stirlerr(j) = stirlerr(j + 1) + (j + ½)·ln(1 + 1/j) − 1`.
fn stirlerr(n: f64) -> f64 {
    if (1.0..=15.0).contains(&n) && n == n.floor() {
        return STIRLERR_TABLE[n as usize];
    }
    let mut j = n;
    let mut acc = 0.0;
    while j < 15.0 {
        acc += (j + 0.5) * (1.0 / j).ln_1p() - 1.0;
        j += 1.0;
    }
    acc + stirling_correction(j)
}

/// Deviance term `x ln(x / np) - dx` where `dx = x - np`, computed without cancellation.
pub(crate) fn bd0_diff(x: f64, dx: f64) -> f64 {
    let sum = 2.0 * x - dx;
    if sum.is_finite() && dx.abs() < 0.1 * sum {
        let v = dx / sum;
        let mut s = dx * v;
        let mut ej = 2.0 * (x * v);
        let v2 = v * v;
        let mut j = 1.0;
        loop {
            ej *= v2;
            let s1 = s + ej / (2.0 * j + 1.0);
            if s1 == s || !s1.is_finite() {
                return s1;
            }
            s = s1;
            j += 1.0;
        }
    }
    let np = x - dx;
    x * (x / np).ln() - dx
}

/// Deviance term `x ln(x / np) + np - x`, computed without cancellation.
fn bd0(x: f64, np: f64) -> f64 {
    let sum = x + np;
    if sum.is_finite() && (x - np).abs() < 0.1 * sum {
        let v = (x - np) / sum;
        let mut s = (x - np) * v;
        let mut ej = 2.0 * (x * v);
        let v2 = v * v;
        let mut j = 1.0;
        loop {
            ej *= v2;
            let s1 = s + ej / (2.0 * j + 1.0);
            if s1 == s || !s1.is_finite() {
                return s1;
            }
            s = s1;
            j += 1.0;
        }
    }
    x * (x / np).ln() + np - x
}

/// Log binomial probability mass `ln P(X = x)` for `X ~ Bin(n, p)` with `q = 1 - p` (Loader 2000).
#[must_use]
pub(crate) fn binom_log_pmf_raw(x: f64, n: f64, p: f64, q: f64) -> f64 {
    if p == 0.0 {
        return if x == 0.0 { 0.0 } else { f64::NEG_INFINITY };
    }
    if q == 0.0 {
        return if x == n { 0.0 } else { f64::NEG_INFINITY };
    }
    if x == 0.0 {
        if n == 0.0 {
            return 0.0;
        }
        return if p < 0.1 {
            -bd0(n, n * q) - n * p
        } else {
            n * q.ln()
        };
    }
    if x == n {
        return if q < 0.1 {
            -bd0(n, n * p) - n * q
        } else {
            n * p.ln()
        };
    }
    if x < 0.0 || x > n {
        return f64::NEG_INFINITY;
    }
    let lc = stirlerr(n) - stirlerr(x) - stirlerr(n - x) - bd0(x, n * p) - bd0(n - x, n * q);
    let lf = (2.0 * PI).ln() + x.ln() + ((n - x) / n).ln();
    lc - 0.5 * lf
}

/// Binomial probability mass P(X = x) for X ~ Bin(n, p) with q = 1 - p (Loader 2000).
#[must_use]
pub fn binom_pmf_raw(x: f64, n: f64, p: f64, q: f64) -> f64 {
    binom_log_pmf_raw(x, n, p, q).exp()
}

/// Poisson probability mass P(X = x) for X ~ Pois(λ) (Loader 2000).
#[must_use]
pub fn poisson_pmf_raw(x: f64, lambda: f64) -> f64 {
    if lambda == 0.0 {
        return if x == 0.0 { 1.0 } else { 0.0 };
    }
    if x == 0.0 {
        return (-lambda).exp();
    }
    if x < 0.0 {
        return 0.0;
    }
    (-stirlerr(x) - bd0(x, lambda)).exp() * (FRAC_1_SQRT_2PI / x.sqrt())
}

// Root finding

/// Solves `f(x) = 0` for a function increasing in x on `(lo, hi)`, using Newton steps with
/// derivative `df` safeguarded by bisection. The bracket is widened geometrically from
/// `guess` as needed. Returns `None` if no bracket or convergence is found.
pub fn solve_increasing(
    f: &dyn Fn(f64) -> Option<f64>,
    df: &dyn Fn(f64) -> f64,
    guess: f64,
    domain_lo: f64,
    domain_hi: f64,
) -> Option<f64> {
    let fg = f(guess)?;
    if fg == 0.0 {
        return Some(guess);
    }
    // Find a bracket [lo, hi] with f(lo) < 0 < f(hi).
    let (mut lo, mut hi) = (guess, guess);
    let mut step = guess.abs().max(1.0);
    if fg < 0.0 {
        loop {
            hi = (hi + step).min(domain_hi);
            if !hi.is_finite() {
                return None;
            }
            if f(hi)? >= 0.0 {
                break;
            }
            if hi >= domain_hi {
                return None;
            }
            lo = hi;
            step *= 2.0;
        }
    } else {
        loop {
            lo = if domain_lo.is_finite() && lo - step <= domain_lo {
                // Approach a finite lower boundary geometrically.
                domain_lo + (lo - domain_lo) / 2.0
            } else {
                lo - step
            };
            if !lo.is_finite() {
                return None;
            }
            if f(lo)? <= 0.0 {
                break;
            }
            if (lo - domain_lo).abs() < f64::MIN_POSITIVE {
                return None;
            }
            hi = lo;
            step *= 2.0;
        }
    }

    let mut x = guess.clamp(lo, hi);
    for _ in 0..400 {
        let fx = f(x)?;
        if fx == 0.0 {
            return Some(x);
        }
        if fx < 0.0 {
            lo = x;
        } else {
            hi = x;
        }
        let d = df(x);
        let mut next = if d > 0.0 && d.is_finite() {
            x - fx / d
        } else {
            f64::NAN
        };
        if !(next > lo && next < hi) {
            next = 0.5 * (lo + hi);
        }
        if (next - x).abs() <= 4.0 * f64::EPSILON * x.abs().max(f64::MIN_POSITIVE)
            || hi - lo <= 4.0 * f64::EPSILON * x.abs().max(f64::MIN_POSITIVE)
        {
            return Some(next);
        }
        x = next;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temme_expansion_agrees_with_series_and_continued_fraction() {
        // At a = 1e8 both methods are valid; Temme's truncation error is < 1e-16 there.
        let a = 1e8;
        for &x in &[0.9995e8, 0.99999e8, 1e8, 1.00001e8, 1.0004e8] {
            let (p_t, q_t) = gamma_pq_temme(a, x);
            let (p_s, q_s) = if x < a + 1.0 {
                let p = gamma_p_series(a, x).unwrap();
                (p, 1.0 - p)
            } else {
                let q = gamma_q_cf(a, x).unwrap();
                (1.0 - q, q)
            };
            let small_t = p_t.min(q_t);
            let small_s = p_s.min(q_s);
            assert!(
                ((small_t - small_s) / small_s).abs() < 1e-11,
                "x = {x}: temme {small_t:e} vs series {small_s:e}"
            );
        }
    }

    #[test]
    fn stirlerr_matches_lgamma_definition() {
        for &n in &[0.5, 1.0, 2.0, 7.5, 14.0, 15.0, 16.0, 40.0] {
            let direct = lgamma(n + 1.0) - (n + 0.5) * f64::ln(n) + n - LN_SQRT_2PI;
            assert!((stirlerr(n) - direct).abs() < 1e-13, "n = {n}");
        }
    }
}
