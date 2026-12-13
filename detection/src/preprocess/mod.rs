//! Предобработка кадра: резкость, контраст, подготовка входа модели.
//! Оценка резкости — дисперсия свёртки с ядром Лапласа 3×3.
mod focus;
mod prep;

pub use focus::laplacian_variance;
pub use prep::Prepare;
