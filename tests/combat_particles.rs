use fast_pack::{ConversionOptions, convert_pack, pack_format_of};
use image::{Rgba, RgbaImage};
use std::{fs, path::Path};

const TEXTURES: &str = "assets/minecraft/textures";
const ATLAS: &str = "assets/minecraft/textures/particle/particles.png";

fn save(root: &Path, name: &str, image: &RgbaImage) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    image.save(path).unwrap();
}

fn read(root: &Path, name: &str) -> RgbaImage {
    image::open(root.join(name)).unwrap().to_rgba8()
}

fn convert(input: &Path, output: &Path, version: &str) {
    convert_pack(
        input,
        output,
        &ConversionOptions {
            tgt_format: pack_format_of(version).unwrap(),
            target_version: Some(version.into()),
            as_zip: false,
            ..Default::default()
        },
        |_, _| {},
    )
    .unwrap();
}

#[test]
fn combat_particles_convert_across_the_1_14_texture_boundary() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    let legacy = temp.path().join("legacy");
    let modern = temp.path().join("modern");
    let restored = temp.path().join("restored");
    fs::create_dir(&source).unwrap();
    fs::write(
        source.join("pack.mcmeta"),
        r#"{"pack":{"pack_format":1,"description":""}}"#,
    )
    .unwrap();
    let colors = [Rgba([241, 32, 101, 255]), Rgba([21, 87, 241, 137])];
    let mut atlas = RgbaImage::from_pixel(256, 256, Rgba([21, 38, 45, 255]));
    for (i, color) in colors.into_iter().enumerate() {
        for y in 64..80 {
            for x in (i + 1) * 16..(i + 2) * 16 {
                atlas.put_pixel(x as u32, y, color);
            }
        }
    }
    save(&source, ATLAS, &atlas);
    let mut sweep = RgbaImage::new(128, 32);
    sweep.put_pixel(65, 18, colors[1]);
    save(&source, &format!("{TEXTURES}/entity/sweep.png"), &sweep);

    convert(&source, &legacy, "1.13.2");
    assert!(
        !legacy
            .join(format!("{TEXTURES}/particle/critical_hit.png"))
            .exists()
    );
    assert_eq!(read(&legacy, ATLAS), atlas);
    convert(&source, &modern, "1.14");
    for (name, color) in [
        ("critical_hit", colors[0]),
        ("enchanted_hit", colors[1]),
        ("damage", colors[1]),
    ] {
        assert_eq!(
            read(&modern, &format!("{TEXTURES}/particle/{name}.png")),
            RgbaImage::from_pixel(16, 16, color)
        );
    }
    let frame = read(&modern, &format!("{TEXTURES}/particle/sweep_6.png"));
    assert_eq!(*frame.get_pixel(1, 10), colors[1]);
    assert_eq!(frame.get_pixel(1, 2)[3], 0);

    fs::remove_file(modern.join(ATLAS)).unwrap();
    fs::remove_file(modern.join(format!("{TEXTURES}/entity/sweep.png"))).unwrap();
    convert(&modern, &restored, "1.12.2");
    let merged = read(&restored, ATLAS);
    for (i, color) in [colors[0], colors[1], colors[1]].into_iter().enumerate() {
        assert_eq!(*merged.get_pixel((i as u32 + 1) * 16, 64), color);
    }
    assert_eq!(
        read(&restored, &format!("{TEXTURES}/entity/sweep.png")),
        sweep
    );
}
