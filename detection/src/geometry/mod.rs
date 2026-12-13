//! Геометрия: гомография, проверка четырёхугольника, вырезание области.
mod contour;
mod crop;
mod homography;

pub use contour::{ContourCheck, check_contour};
pub use crop::order_corners;
pub use crop::{CropResult, Cropper};
pub use homography::{
    Homography, HomographyError, Point2, apply_homography, build_homography, invert_homography,
};
mod overlap;
pub use overlap::quad_iou;
mod edges;
pub use edges::{Refinement, refine_region, retain_supported};
