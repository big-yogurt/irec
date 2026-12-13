//! Проверка четырёхугольника.
//!
//! Кандидат отклоняется как «геометрия непригодна», если:
//! - координаты не конечны (NaN или infinity);
//! - есть совпадающие вершины;
//! - контур не выпуклый;
//! - площадь ниже заданного минимума;
//! - вершины вне допустимых границ кадра.
//!
//! Выпуклость проверяется так: для каждой стороны четырёхугольника
//! все остальные вершины должны лежать по одну сторону от прямой,
//! проходящей через эту сторону. Это эквивалентно отсутствию
//! вогнутых углов и самопересечений.

use crate::data::Point;

/// Минимальная площадь четырёхугольника в пикселях.
/// Меньше — кандидат считается шумом, а не областью кода.
const MIN_AREA_PX: f32 = 64.0;

/// Максимальное расстояние между вершинами допустимого совпадения (пиксели).
const COINCIDE_EPSILON: f32 = 1e-3;

/// Результат проверки четырёхугольника.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContourCheck {
    /// Контур пригоден для выравнивания.
    Valid,
    /// Конечность координат нарушена (NaN или infinity).
    NonFinite,
    /// Есть совпадающие вершины.
    CoincidentCorners,
    /// Контур не выпуклый.
    NotConvex,
    /// Площадь ниже минимальной.
    TooSmall,
    /// Вершины вне границ кадра.
    OutOfBounds,
}

/// Проверить четырёхугольник по правилам.
///
/// `frame_w` и `frame_h` — размеры исходного кадра в пикселях.
pub fn check_contour(corners: &[Point; 4], frame_w: f32, frame_h: f32) -> ContourCheck {
    // 1. Конечность координат.
    for p in corners {
        if !p.x.is_finite() || !p.y.is_finite() {
            return ContourCheck::NonFinite;
        }
    }

    // 2. Совпадающие вершины.
    for i in 0..4 {
        for j in i + 1..4 {
            let d = dist(corners[i], corners[j]);
            if d < COINCIDE_EPSILON {
                return ContourCheck::CoincidentCorners;
            }
        }
    }

    // 3. Вершины в границах кадра (с небольшим допуском на края).
    for p in corners {
        if p.x < -1.0 || p.x > frame_w + 1.0 || p.y < -1.0 || p.y > frame_h + 1.0 {
            return ContourCheck::OutOfBounds;
        }
    }

    // 4. Площадь: ниже минимальной — кандидат считается шумом.
    let area = abs_area(corners);
    if area < MIN_AREA_PX {
        return ContourCheck::TooSmall;
    }

    // 5. Выпуклость: для каждой стороны все остальные вершины
    // должны лежать по одну сторону от прямой через эту сторону.
    // Вершина, лежащая точно на прямой стороны (но не являющаяся
    // её концом), означает вогнутость или вырожденность контура.
    for i in 0..4 {
        let a = corners[i];
        let b = corners[(i + 1) % 4];
        let ab = (b.x - a.x, b.y - a.y);

        // Знаки для вершин, не являющихся концом этой стороны.
        let mut first_sign: Option<f32> = None;
        for (j, p) in corners.iter().enumerate() {
            if j == i || j == (i + 1) % 4 {
                continue;
            }
            let ap = (p.x - a.x, p.y - a.y);
            let side = ap.0 * ab.1 - ap.1 * ab.0;

            if side.abs() < 1e-9 {
                // Точка на прямой стороны — контур вырожденный/вогнутый.
                return ContourCheck::NotConvex;
            }

            let sign = side.signum();
            match first_sign {
                None => first_sign = Some(sign),
                Some(fs) => {
                    if sign != fs {
                        // Вершины по разные стороны от прямой — не выпуклый.
                        return ContourCheck::NotConvex;
                    }
                }
            }
        }
    }

    ContourCheck::Valid
}

/// Площадь четырёхугольника (абсолютная, формула Шепарда).
fn abs_area(c: &[Point; 4]) -> f32 {
    let mut sum = 0.0;
    for i in 0..4 {
        let j = (i + 1) % 4;
        sum += c[i].x * c[j].y - c[j].x * c[i].y;
    }
    (sum / 2.0).abs()
}

fn dist(a: Point, b: Point) -> f32 {
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    (dx * dx + dy * dy).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(w: f32, h: f32) -> [Point; 4] {
        [
            Point { x: 0.0, y: 0.0 },
            Point { x: w, y: 0.0 },
            Point { x: w, y: h },
            Point { x: 0.0, y: h },
        ]
    }

    #[test]
    fn valid_square() {
        assert_eq!(
            check_contour(&square(100.0, 100.0), 640.0, 480.0),
            ContourCheck::Valid
        );
    }

    #[test]
    fn nan_is_rejected() {
        let mut c = square(100.0, 100.0);
        c[2].x = f32::NAN;
        assert_eq!(check_contour(&c, 640.0, 480.0), ContourCheck::NonFinite);
    }

    #[test]
    fn infinity_is_rejected() {
        let mut c = square(100.0, 100.0);
        c[3].y = f32::INFINITY;
        assert_eq!(check_contour(&c, 640.0, 480.0), ContourCheck::NonFinite);
    }

    #[test]
    fn coincident_corners_rejected() {
        let mut c = square(100.0, 100.0);
        c[1] = c[0];
        assert_eq!(
            check_contour(&c, 640.0, 480.0),
            ContourCheck::CoincidentCorners
        );
    }

    #[test]
    fn too_small_rejected() {
        let tiny = [
            Point { x: 0.0, y: 0.0 },
            Point { x: 5.0, y: 0.0 },
            Point { x: 5.0, y: 5.0 },
            Point { x: 0.0, y: 5.0 },
        ];
        assert_eq!(check_contour(&tiny, 640.0, 480.0), ContourCheck::TooSmall);
    }

    #[test]
    fn out_of_bounds_rejected() {
        let mut c = square(100.0, 100.0);
        c[2].x = 700.0; // за пределами кадра 640
        assert_eq!(check_contour(&c, 640.0, 480.0), ContourCheck::OutOfBounds);
    }

    #[test]
    fn non_convex_rejected() {
        // Выпуклый квадрат с «вдавленной» вершиной: контур не выпуклый.
        let concave = [
            Point { x: 0.0, y: 0.0 },
            Point { x: 100.0, y: 0.0 },
            Point { x: 50.0, y: 50.0 }, // вдавленная вершина
            Point { x: 0.0, y: 100.0 },
        ];
        assert_eq!(
            check_contour(&concave, 640.0, 480.0),
            ContourCheck::NotConvex
        );
    }

    #[test]
    fn tilted_square_is_valid() {
        // Наклонный символ: не должен отклоняться по знаменателю.
        let tilted = [
            Point { x: 10.0, y: 20.0 },
            Point { x: 110.0, y: 30.0 },
            Point { x: 105.0, y: 125.0 },
            Point { x: 5.0, y: 115.0 },
        ];
        assert_eq!(check_contour(&tilted, 640.0, 480.0), ContourCheck::Valid);
    }
}
