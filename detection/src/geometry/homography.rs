//! Гомография по четырём углам.
//!
//! Матрица H размера 3×3 сопоставляет четыре угла исходного кадра
//! углам выровненной области. При h₃₃ = 1 восемь неизвестных находятся
//! из восьми линейных уравнений (система 8×8 решается методом Гаусса).
//!
//! Вырожденную и плохо обусловленную конфигурацию отклоняем как
//! непригодную геометрию. Знаменатель меньше 10^(-10) означает,
//! что точка не строится.

/// Матрица гомографии 3×3, хранится построчно: [h00, h01, h02, h10, h11, h12, h20, h21, h22].
pub type Homography = [f64; 9];

/// Порог обусловленности: определитель системы меньше — конфигурация
/// считается плохо обусловленной (вырожденной).
const MIN_DETERMINANT: f64 = 1e-9;

/// Модуль знаменателя, ниже которого точка не строится (10^(-10)).
const DENOMINATOR_EPSILON: f64 = 1e-10;

/// Ошибка построения гомографии.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HomographyError {
    /// Меньше четырёх различных пар точек.
    NotEnoughPoints,
    /// Система вырождена или плохо обусловлена.
    Degenerate,
    /// Численное решение не сошлось.
    NumericalFailure,
}

/// Построить гомографию по четырём парам соответствующих точек.
///
/// `src` — четыре угла в координатах исходного кадра (порядок ВЛ, ВП, НП, НЛ),
/// `dst` — четыре угла выровненной области в том же порядке.
pub fn build_homography(
    src: &[Point2; 4],
    dst: &[Point2; 4],
) -> Result<Homography, HomographyError> {
    // Все точки должны быть конечными.
    for p in src.iter().chain(dst.iter()) {
        if !p.x.is_finite() || !p.y.is_finite() {
            return Err(HomographyError::NumericalFailure);
        }
    }

    // Восемь линейных уравнений для h00..h21 (h22 = 1).
    // Для каждой пары (x, y) → (u, v):
    //   h00*x + h01*y + h02 - h20*x*u - h21*y*u = u
    //   h10*x + h11*y + h12 - h20*x*v - h21*y*v = v
    // Матрица 8×9: восемь неизвестных h00..h21, свободный член в 9-м столбце
    // (заполняется из b в solve_linear_system).
    let mut a = [[0.0f64; 9]; 8];
    let mut b = [0.0f64; 8];

    for i in 0..4 {
        let (x, y) = (src[i].x as f64, src[i].y as f64);
        let (u, v) = (dst[i].x as f64, dst[i].y as f64);

        a[2 * i] = [x, y, 1.0, 0.0, 0.0, 0.0, -x * u, -y * u, 0.0];
        b[2 * i] = u;

        a[2 * i + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -x * v, -y * v, 0.0];
        b[2 * i + 1] = v;
    }

    // Метод Гаусса с выбором главного элемента.
    let solution = solve_linear_system(&mut a, &mut b)?;

    // Собираем матрицу H: h22 = 1.
    let h: Homography = [
        solution[0],
        solution[1],
        solution[2],
        solution[3],
        solution[4],
        solution[5],
        solution[6],
        solution[7],
        1.0,
    ];

    Ok(h)
}

/// Точка 2D в координатах float32 (для совместимости с data::Point).
#[derive(Debug, Clone, Copy)]
pub struct Point2 {
    pub x: f32,
    pub y: f32,
}

/// Применить гомографию к точке. Возвращает None, если знаменатель
/// меньше DENOMINATOR_EPSILON (точка не строится).
pub fn apply_homography(h: &Homography, p: &Point2) -> Option<Point2> {
    let x = p.x as f64;
    let y = p.y as f64;
    let denom = h[6] * x + h[7] * y + h[8];
    if denom.abs() < DENOMINATOR_EPSILON {
        return None;
    }
    let u = (h[0] * x + h[1] * y + h[2]) / denom;
    let v = (h[3] * x + h[4] * y + h[5]) / denom;
    Some(Point2 {
        x: u as f32,
        y: v as f32,
    })
}

/// Обратное применение гомографии (кадр → выровненная область).
pub fn invert_homography(h: &Homography) -> Option<Homography> {
    // Для h33 = 1 обратная матрица существует, если определитель != 0.
    let det = h[0] * (h[4] * h[8] - h[5] * h[7]) - h[1] * (h[3] * h[8] - h[5] * h[6])
        + h[2] * (h[3] * h[7] - h[4] * h[6]);
    if det.abs() < MIN_DETERMINANT {
        return None;
    }
    let inv = [
        (h[4] * h[8] - h[5] * h[7]) / det,
        (h[2] * h[7] - h[1] * h[8]) / det,
        (h[1] * h[5] - h[2] * h[4]) / det,
        (h[5] * h[6] - h[3] * h[8]) / det,
        (h[0] * h[8] - h[2] * h[6]) / det,
        (h[2] * h[3] - h[0] * h[5]) / det,
        (h[3] * h[7] - h[4] * h[6]) / det,
        (h[1] * h[6] - h[0] * h[7]) / det,
        (h[0] * h[4] - h[1] * h[3]) / det,
    ];
    Some(inv)
}

/// Решить систему 8×8 методом Гаусса с выбором главного элемента.
/// `a` — матрица 8×9 (8 неизвестных + свободный член в последнем столбце),
/// `b` — свободные члены (копируются в a для удобства).
fn solve_linear_system(
    a: &mut [[f64; 9]; 8],
    b: &mut [f64; 8],
) -> Result<[f64; 8], HomographyError> {
    // Переносим свободные члены в матрицу.
    for i in 0..8 {
        a[i][8] = b[i];
    }

    // Прямой ход: приведение к треугольному виду с выбором главного элемента.
    for col in 0..8 {
        // Поиск строки с максимальным по модулю элементом в столбце col.
        let mut max_row = col;
        let mut max_val = a[col][col].abs();
        for (row, values) in a.iter().enumerate().skip(col + 1) {
            if values[col].abs() > max_val {
                max_val = values[col].abs();
                max_row = row;
            }
        }

        if max_val < MIN_DETERMINANT {
            return Err(HomographyError::Degenerate);
        }

        // Перестановка строк.
        if max_row != col {
            a.swap(max_row, col);
        }

        // Нормализация текущей строки.
        let pivot = a[col][col];
        for value in &mut a[col][col..] {
            *value /= pivot;
        }
        let normalized = a[col];

        // Вычитание текущей строки из остальных.
        for (row, values) in a.iter_mut().enumerate() {
            let factor = values[col];
            if row != col && factor != 0.0 {
                for (value, coefficient) in values[col..].iter_mut().zip(&normalized[col..]) {
                    *value -= factor * coefficient;
                }
            }
        }
    }

    // Обратный ход не нужен: матрица уже приведена к единичной
    // (метод Гаусса-Жордана), решение в a[i][8].
    let mut solution = [0.0f64; 8];
    for i in 0..8 {
        solution[i] = a[i][8];
        if !solution[i].is_finite() {
            return Err(HomographyError::NumericalFailure);
        }
    }

    Ok(solution)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(x: f32, y: f32) -> Point2 {
        Point2 { x, y }
    }

    #[test]
    fn identity_for_identical_points() {
        let src = [
            pt(0.0, 0.0),
            pt(100.0, 0.0),
            pt(100.0, 100.0),
            pt(0.0, 100.0),
        ];
        let dst = src;
        let h = build_homography(&src, &dst).unwrap();

        // H должна быть близка к единичной (с точностью до масштабирования).
        assert!((h[0] - 1.0).abs() < 1e-6, "h00 = {}", h[0]);
        assert!((h[4] - 1.0).abs() < 1e-6, "h11 = {}", h[4]);
        assert!((h[8] - 1.0).abs() < 1e-9, "h22 = {}", h[8]);
    }

    #[test]
    fn maps_corners_correctly() {
        let src = [
            pt(10.0, 20.0),
            pt(110.0, 30.0),
            pt(105.0, 125.0),
            pt(5.0, 115.0),
        ];
        let dst = [pt(0.0, 0.0), pt(64.0, 0.0), pt(64.0, 64.0), pt(0.0, 64.0)];

        let h = build_homography(&src, &dst).unwrap();

        for i in 0..4 {
            let mapped = apply_homography(&h, &src[i]).unwrap();
            assert!(
                (mapped.x - dst[i].x).abs() < 1e-3,
                "corner {}: x {} != {}",
                i,
                mapped.x,
                dst[i].x
            );
            assert!(
                (mapped.y - dst[i].y).abs() < 1e-3,
                "corner {}: y {} != {}",
                i,
                mapped.y,
                dst[i].y
            );
        }
    }

    #[test]
    fn degenerate_collinear_rejected() {
        // Все точки на одной прямой — вырожденная конфигурация.
        let src = [pt(0.0, 0.0), pt(10.0, 10.0), pt(20.0, 20.0), pt(30.0, 30.0)];
        let dst = [pt(0.0, 0.0), pt(10.0, 0.0), pt(20.0, 0.0), pt(30.0, 0.0)];
        let result = build_homography(&src, &dst);
        assert!(
            result.is_err(),
            "collinear must be rejected, got {:?}",
            result
        );
    }

    #[test]
    fn apply_homography_respects_denominator_epsilon() {
        // Матрица с нулевым знаменателем в точке.
        let h = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
        assert!(apply_homography(&h, &pt(5.0, 5.0)).is_none());
    }

    #[test]
    fn invert_roundtrips() {
        let src = [
            pt(10.0, 20.0),
            pt(110.0, 30.0),
            pt(105.0, 125.0),
            pt(5.0, 115.0),
        ];
        let dst = [pt(0.0, 0.0), pt(64.0, 0.0), pt(64.0, 64.0), pt(0.0, 64.0)];

        let h = build_homography(&src, &dst).unwrap();
        let inv = invert_homography(&h).unwrap();

        // Применение H затем H⁻¹ должно вернуть исходную точку.
        for point in &src {
            let fwd = apply_homography(&h, point).unwrap();
            let back = apply_homography(&inv, &fwd).unwrap();
            assert!(
                (back.x - point.x).abs() < 1e-2,
                "roundtrip x: {} vs {}",
                back.x,
                point.x
            );
            assert!(
                (back.y - point.y).abs() < 1e-2,
                "roundtrip y: {} vs {}",
                back.y,
                point.y
            );
        }
    }
}
