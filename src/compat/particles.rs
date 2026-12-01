use super::assets::{AssetReport, open, save};
use crate::packfs::{self as fs, PathExt};
use anyhow::Result;
use image::{GenericImage, RgbaImage, imageops};
use std::path::Path;

const ATLAS: &str = "assets/minecraft/textures/particle/particles.png";
const SWEEP_ATLAS: &str = "assets/minecraft/textures/entity/sweep.png";
const PARTICLES: [(&str, &str, u32); 3] = [
    ("crit", "critical_hit", 65),
    ("enchanted_hit", "enchanted_hit", 66),
    ("damage_indicator", "damage", 67),
];
const EARLY_ATLAS: &[u8] = include_bytes!("../../assets/particles/atlas-1.8.9.png");
const LEGACY_ATLAS: &[u8] = include_bytes!("../../assets/particles/atlas-1.12.2.png");
const LATE_ATLAS: &[u8] = include_bytes!("../../assets/particles/atlas-1.13.2.png");
const LEGACY_SWEEP: &[u8] = include_bytes!("../../assets/particles/sweep-1.13.2.png");

fn texture(name: &str) -> String {
    format!("assets/minecraft/textures/particle/{name}.png")
}

fn cell(image: &RgbaImage, index: u32) -> RgbaImage {
    let side = image.width() / 16;
    imageops::crop_imm(image, index % 16 * side, index / 16 * side, side, side).to_image()
}

fn read_atlas(root: &Path, name: &str, ratio: u32, report: &mut AssetReport) -> Option<RgbaImage> {
    let path = root.join(name);
    if !path.pack_is_file() {
        return None;
    }
    match open(&path) {
        Ok(image)
            if image.width() == image.height().saturating_mul(ratio)
                && image.width().is_multiple_of(16) =>
        {
            Some(image)
        }
        _ => {
            report.warnings.push(format!(
                "战斗粒子图集无法读取或比例不符，保留原文件：{name}"
            ));
            None
        }
    }
}

fn split(root: &Path, source: u32, report: &mut AssetReport) -> Result<()> {
    let mut added = 0;
    if let Some(atlas) = read_atlas(root, ATLAS, 1, report) {
        for (_, name, index) in PARTICLES {
            let path = root.join(texture(name));
            if path.pack_exists() {
                continue;
            }
            let sprite = cell(&atlas, if index == 67 && source < 2 { 66 } else { index });
            if index == 67 && source < 2 {
                // Pre-1.9 packs style melee hits with the magic-crit tile.
                let vanilla = image::load_from_memory(EARLY_ATLAS)?.to_rgba8();
                let original = cell(&vanilla, 66);
                if sprite
                    == imageops::resize(
                        &original,
                        sprite.width(),
                        sprite.height(),
                        imageops::Nearest,
                    )
                {
                    continue;
                }
            }
            save(root, &path, &sprite)?;
            added += 1;
        }
    }
    if let Some(atlas) = read_atlas(root, SWEEP_ATLAS, 4, report) {
        let side = atlas.width() / 4;
        for i in 0..8 {
            let path = root.join(texture(&format!("sweep_{i}")));
            if path.pack_exists() {
                continue;
            }
            let frame = imageops::crop_imm(&atlas, i % 4 * side, i / 4 * side / 2, side, side / 2);
            let mut sprite = RgbaImage::new(side, side);
            sprite.copy_from(&*frame, 0, side / 4)?;
            save(root, &path, &sprite)?;
            added += 1;
        }
    }
    if added > 0 {
        report
            .converted
            .push(format!("战斗粒子：从旧图集拆出 {added} 张贴图"));
    }
    Ok(())
}

fn modern_sprite(root: &Path, particle: &str, default: &str, frame: usize) -> Option<RgbaImage> {
    let description = root.join(format!("assets/minecraft/particles/{particle}.json"));
    let path = if let Some(value) = fs::read(description)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
    {
        let id = value.get("textures")?.as_array()?.get(frame)?.as_str()?;
        let (namespace, name) = id.split_once(':').unwrap_or(("minecraft", id));
        let valid_part = |s: &str| {
            !s.is_empty()
                && !matches!(s, "." | "..")
                && s.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.')
                })
        };
        if !valid_part(namespace) || !name.split('/').all(valid_part) {
            return None;
        }
        format!("assets/{namespace}/textures/particle/{name}.png")
    } else {
        texture(default)
    };
    open(&root.join(path))
        .ok()
        .filter(|image| (1..=256).contains(&image.width()) && (1..=256).contains(&image.height()))
}

fn join(root: &Path, target: u32, report: &mut AssetReport) -> Result<()> {
    let mut sprites = PARTICLES.map(|(kind, name, _)| modern_sprite(root, kind, name, 0));
    if target < 2 {
        let damage = sprites[2].take();
        if sprites[1].is_none() {
            sprites[1] = damage;
        }
    }
    if sprites.iter().any(Option::is_some) {
        let original = read_atlas(root, ATLAS, 1, report);
        let existing = original.is_some();
        let base = match original {
            Some(atlas) => atlas,
            None => image::load_from_memory(match target {
                0..=1 => EARLY_ATLAS,
                2..=3 => LEGACY_ATLAS,
                _ => LATE_ATLAS,
            })?
            .to_rgba8(),
        };
        let side = sprites
            .iter()
            .flatten()
            .fold(base.width() / 16, |side, image| {
                side.max(image.width()).max(image.height())
            });
        let mut atlas = imageops::resize(&base, side * 16, side * 16, imageops::Nearest);
        for ((_, _, index), sprite) in PARTICLES.into_iter().zip(sprites) {
            if let Some(sprite) = sprite {
                let cell = imageops::resize(&sprite, side, side, imageops::Nearest);
                atlas.copy_from(&cell, index % 16 * side, index / 16 * side)?;
            }
        }
        if !existing || atlas != base {
            save(root, &root.join(ATLAS), &atlas)?;
            report
                .converted
                .push("战斗粒子：将独立贴图合入旧版粒子图集".into());
        }
    }

    if target >= 2 {
        let frames = std::array::from_fn::<_, 8, _>(|i| {
            modern_sprite(root, "sweep_attack", &format!("sweep_{i}"), i)
        });
        if frames.iter().any(Option::is_some) {
            let original = read_atlas(root, SWEEP_ATLAS, 4, report);
            let existing = original.is_some();
            let base = match original {
                Some(atlas) => atlas,
                None => image::load_from_memory(LEGACY_SWEEP)?.to_rgba8(),
            };
            let side = frames
                .iter()
                .flatten()
                .fold(base.height(), |side, frame| {
                    side.max(frame.width()).max(frame.height())
                })
                .next_multiple_of(4);
            let mut atlas = imageops::resize(&base, side * 4, side, imageops::Nearest);
            for (i, frame) in (0..8).zip(frames) {
                let Some(frame) = frame else { continue };
                let margin = frame.height() / 4;
                let padded = frame.width() == frame.height()
                    && margin > 0
                    && frame.enumerate_pixels().all(|(_, y, pixel)| {
                        (margin..frame.height() - margin).contains(&y) || pixel[3] == 0
                    });
                let frame = if padded {
                    imageops::crop_imm(
                        &frame,
                        0,
                        margin,
                        frame.width(),
                        frame.height() - 2 * margin,
                    )
                    .to_image()
                } else {
                    frame
                };
                let frame = imageops::resize(&frame, side, side / 2, imageops::Nearest);
                atlas.copy_from(&frame, i % 4 * side, i / 4 * side / 2)?;
            }
            if !existing || atlas != base {
                save(root, &root.join(SWEEP_ATLAS), &atlas)?;
                report
                    .converted
                    .push("横扫粒子：将动画帧合入旧版图集".into());
            }
        }
    }
    Ok(())
}

pub(crate) fn migrate(
    root: &Path,
    source: u32,
    target: u32,
    target_version: &str,
    report: &mut AssetReport,
) -> Result<()> {
    // 1.13 and 1.14 both use pack format 4.
    if target > 4
        || (target == 4 && (target_version == "1.14" || target_version.starts_with("1.14.")))
    {
        if source <= 4 {
            split(root, source, report)?;
        }
    } else if source >= 4 {
        join(root, target, report)?;
    }
    Ok(())
}
