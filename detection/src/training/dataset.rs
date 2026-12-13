use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

pub struct DatasetReport {
    pub examples: i32,
    pub rejected: Vec<String>,
    pub sha256: String,
}

fn confined(root: &Path, path: &Path) -> Option<PathBuf> {
    let root = root.canonicalize().ok()?;
    let path = path.canonicalize().ok()?;
    path.starts_with(&root).then_some(path)
}

pub fn synthetic(root: &Path, target: &str) -> Result<DatasetReport, String> {
    if root.exists() {
        return Err("каталог набора уже существует".into());
    }
    match target {
        "detector" => write_detector(root),
        "recovery" => write_recovery(root),
        _ => Err("неизвестный тип набора".into()),
    }
}

fn write_detector(root: &Path) -> Result<DatasetReport, String> {
    for split in ["train", "val", "test"] {
        fs::create_dir_all(root.join("images").join(split)).map_err(|e| e.to_string())?;
        fs::create_dir_all(root.join("labels").join(split)).map_err(|e| e.to_string())?;
    }
    let mut hasher = Sha256::new();
    for (index, split) in [("a", "train"), ("b", "val"), ("c", "test"), ("d", "train")] {
        let name = format!("sample-{index}");
        let image = square(64, 18, 46);
        let path = root.join("images").join(split).join(format!("{name}.png"));
        image.save(&path).map_err(|e| e.to_string())?;
        let label = "0 0.5 0.5 0.4375 0.4375 0.28125 0.28125 2 0.71875 0.28125 2 0.71875 0.71875 2 0.28125 0.71875 2\n";
        fs::write(
            root.join("labels").join(split).join(format!("{name}.txt")),
            label,
        )
        .map_err(|e| e.to_string())?;
        hasher.update(name.as_bytes());
        hasher.update(label.as_bytes());
    }
    fs::write(
        root.join("dataset.yaml"),
        "train: images/train\nval: images/val\ntest: images/test\nnames:\n  0: data_matrix\nkpt_shape: [4, 3]\n",
    )
    .map_err(|e| e.to_string())?;
    Ok(DatasetReport {
        examples: 4,
        rejected: Vec::new(),
        sha256: hex(hasher.finalize()),
    })
}

fn square(size: u32, x0: u32, x1: u32) -> image::GrayImage {
    let mut image = image::GrayImage::from_pixel(size, size, image::Luma([180]));
    for y in x0..x1 {
        for x in x0..x1 {
            image.put_pixel(x, y, image::Luma([20]));
        }
    }
    image
}

fn write_recovery(root: &Path) -> Result<DatasetReport, String> {
    let mut hasher = Sha256::new();
    for split in ["train", "val"] {
        fs::create_dir_all(root.join(split).join("imgs")).map_err(|e| e.to_string())?;
        fs::create_dir_all(root.join(split).join("masks")).map_err(|e| e.to_string())?;
        for index in 0..2 {
            let name = format!("{split}-{index}.png");
            let image = square(256, 64, 192);
            let mut mask = image::GrayImage::from_pixel(256, 256, image::Luma([0]));
            for y in 64..192 {
                for x in 64..192 {
                    mask.put_pixel(x, y, image::Luma([255]));
                }
            }
            image
                .save(root.join(split).join("imgs").join(&name))
                .map_err(|e| e.to_string())?;
            mask.save(root.join(split).join("masks").join(&name))
                .map_err(|e| e.to_string())?;
            hasher.update(name.as_bytes());
        }
    }
    Ok(DatasetReport {
        examples: 4,
        rejected: Vec::new(),
        sha256: hex(hasher.finalize()),
    })
}

pub fn inspect(root: &Path, target: &str) -> Result<DatasetReport, String> {
    let root = confined(root, root).ok_or("набор вне разрешённого каталога")?;
    match target {
        "detector" => inspect_detector(&root),
        "recovery" => inspect_recovery(&root),
        _ => Err("неизвестный тип набора".into()),
    }
}

fn inspect_detector(root: &Path) -> Result<DatasetReport, String> {
    let mut examples = 0;
    let mut rejected = Vec::new();
    let mut hasher = Sha256::new();
    let mut names = std::collections::HashSet::new();
    for split in ["train", "val", "test"] {
        let images = root.join("images").join(split);
        let labels = root.join("labels").join(split);
        if !images.is_dir() {
            if split != "test" {
                rejected.push(format!("{split}: нет images/{split}"));
            }
            continue;
        }
        for entry in fs::read_dir(&images).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            if path
                .symlink_metadata()
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(true)
            {
                rejected.push(format!("{}: ссылки запрещены", path.display()));
                continue;
            }
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_owned();
            if !names.insert(format!("{split}:{stem}")) {
                rejected.push(format!("{stem}: повтор в {split}"));
                continue;
            }
            if names
                .iter()
                .any(|other| other.ends_with(&format!(":{stem}")) && !other.starts_with(split))
            {
                rejected.push(format!("{stem}: утечка между разбиениями"));
                continue;
            }
            let label = labels.join(format!("{stem}.txt"));
            match fs::read_to_string(&label) {
                Ok(text) if text.trim().is_empty() => {
                    examples += 1;
                    hasher.update(stem.as_bytes());
                }
                Ok(text) => match pose_line(text.trim()) {
                    Ok(()) => {
                        examples += 1;
                        hasher.update(text.as_bytes());
                    }
                    Err(reason) => rejected.push(format!("{stem}: {reason}")),
                },
                Err(_) => rejected.push(format!("{stem}: нет метки")),
            }
        }
    }
    if examples == 0 {
        rejected.push("нет пригодных примеров".into());
    }
    Ok(DatasetReport {
        examples,
        rejected,
        sha256: hex(hasher.finalize()),
    })
}

fn pose_line(text: &str) -> Result<(), String> {
    let values: Vec<&str> = text.split_whitespace().collect();
    if values.len() != 17 {
        return Err("ожидается класс, рамка и четыре точки".into());
    }
    if values[0] != "0" {
        return Err("класс должен быть 0".into());
    }
    for value in &values[1..] {
        let number: f32 = value.parse().map_err(|_| "координата не число")?;
        if !number.is_finite() || !(0.0..=2.0).contains(&number) {
            return Err("координата вне диапазона".into());
        }
    }
    Ok(())
}

fn inspect_recovery(root: &Path) -> Result<DatasetReport, String> {
    let mut examples = 0;
    let mut rejected = Vec::new();
    let mut hasher = Sha256::new();
    for split in ["train", "val"] {
        let images = root.join(split).join("imgs");
        let masks = root.join(split).join("masks");
        if !images.is_dir() || !masks.is_dir() {
            rejected.push(format!("{split}: нет пары imgs/masks"));
            continue;
        }
        for entry in fs::read_dir(&images).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let mask = masks.join(name);
            if !mask.is_file() {
                rejected.push(format!("{name}: нет маски"));
                continue;
            }
            match (image::open(&path), image::open(&mask)) {
                (Ok(image), Ok(mask_image))
                    if image.width() == mask_image.width()
                        && image.height() == mask_image.height() =>
                {
                    let raw = mask_image.to_luma8();
                    if raw.pixels().all(|pixel| pixel.0[0] == 0) {
                        rejected.push(format!("{name}: пустая маска"));
                    } else {
                        examples += 1;
                        hasher.update(name.as_bytes());
                    }
                }
                _ => rejected.push(format!("{name}: форма пары не совпала")),
            }
        }
    }
    Ok(DatasetReport {
        examples,
        rejected,
        sha256: hex(hasher.finalize()),
    })
}

fn hex(bytes: impl AsRef<[u8]>) -> String {
    bytes
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
