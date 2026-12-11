//! Reading a scene in the upstream file formats, from files written here.

use std::fmt::Write as _;
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use arbrume_ecosystem::{Buffers, Climate, EcosystemData, ResourceData, example};

/// Writes a grayscale PNG of `width` columns from 8-bit or 16-bit samples.
fn write_png(path: &Path, width: u32, color: png::ColorType, depth: png::BitDepth, data: &[u8]) {
    let bytes = color.samples()
        * if depth == png::BitDepth::Sixteen {
            2
        } else {
            1
        };
    let height = data.len() as u32 / (width * bytes as u32);
    let mut encoder = png::Encoder::new(BufWriter::new(File::create(path).unwrap()), width, height);
    encoder.set_color(color);
    encoder.set_depth(depth);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(data)
        .unwrap();
}

/// An environment folder of 100 by 80 meters: a ramp from 1000 to 1200 m along `x`.
fn write_env(dir: &Path) {
    let (nx, ny) = (50_u32, 40_u32);
    let mut info = String::from("heightField: 100 80 1000 1200\nsunlight: \n");
    for month in 0..12 {
        writeln!(info, "  0 {}", 10 + month).unwrap();
    }
    info += "moisture: \n  0.5 1\n";
    std::fs::write(dir.join("info.txt"), info).unwrap();
    let gray16 = png::ColorType::Grayscale;
    let ramp = (0..nx * ny).flat_map(|k| (((k % nx) * 65535 / (nx - 1)) as u16).to_be_bytes());
    let ramp: Vec<u8> = ramp.collect();
    write_png(
        &dir.join("heightField.png"),
        nx,
        gray16,
        png::BitDepth::Sixteen,
        &ramp,
    );
    let half = vec![128_u8; (nx * ny) as usize];
    for month in 0..12 {
        let name = format!("sunlight_{month}.png");
        write_png(&dir.join(name), nx, gray16, png::BitDepth::Eight, &half);
    }
    write_png(
        &dir.join("moisture.png"),
        nx,
        gray16,
        png::BitDepth::Eight,
        &vec![255; half.len()],
    );
    let masked = (0..nx * ny).flat_map(|k| [if k % nx < 10 { 255 } else { 0 }, 255]);
    let masked: Vec<u8> = masked.collect();
    let gray_alpha = png::ColorType::GrayscaleAlpha;
    write_png(
        &dir.join("mask.png"),
        nx,
        gray_alpha,
        png::BitDepth::Eight,
        &masked,
    );
}

#[test]
fn an_environment_folder_is_read_like_upstream() {
    let dir = tempfile::tempdir().unwrap();
    write_env(dir.path());
    let scene = ResourceData::load_env(dir.path(), &Climate::default()).unwrap();
    assert_eq!(scene.size, [100.0, 80.0]);
    assert_eq!(scene.cells(), [50, 40]);
    assert_eq!(scene.height_field.get_range(), (1000.0, 1200.0));
    let june = scene.sun_map[5].at(7, 7);
    assert!((june - 15.0 * 128.0 / 255.0).abs() < 1e-4, "{june}");
    assert_eq!(scene.moist_map.at(3, 3), 1.0);
    assert_eq!(
        (scene.mask_map.at(2, 5), scene.mask_map.at(30, 5)),
        (1.0, 0.0)
    );
    assert!(scene.wind_map.is_none());
    let temps = &scene.temp_map;
    assert_eq!((temps.map.at(0, 0), temps.map.at(49, 0)), (0.0, 1.0));
    let lapse = temps.min_temps[6] - temps.max_temps[6];
    assert!((lapse - 200.0 / 153.8).abs() < 1e-9, "{lapse}");

    let buffers = Buffers::new(&scene, &example::ecosystem()).unwrap();
    assert_eq!(buffers.resource_layers, 12);
    assert_eq!(buffers.resources.len(), 12 * 50 * 40);
    let slope = buffers.resources[11 * 2000 + 20 * 50 + 25];
    assert!(
        slope > 0.5 && slope < 1.2,
        "a ramp of 200 m over 100 m: {slope}"
    );
    assert_eq!(buffers.temp_bounds.len(), 18);

    std::fs::remove_file(dir.path().join("moisture.png")).unwrap();
    assert!(ResourceData::load_env(dir.path(), &Climate::default()).is_err());
}

#[test]
fn light_patterns_are_read_by_species_and_sorted_by_height() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("conifer");
    std::fs::create_dir(&folder).unwrap();
    let gray = png::ColorType::Grayscale;
    let small: Vec<u8> = [0_u16, 0, 0, 0, 65535, 0, 0, 0, 0]
        .iter()
        .flat_map(|v| v.to_be_bytes())
        .collect();
    write_png(
        &folder.join("lip_25.5_150_17.png"),
        5,
        gray,
        png::BitDepth::Eight,
        &[51; 25],
    );
    write_png(
        &folder.join("lip_5.08_16.9_30.png"),
        3,
        gray,
        png::BitDepth::Sixteen,
        &small,
    );
    let mut ecosystem = EcosystemData::from_json(example::SPECIES_JSON).unwrap();
    ecosystem.load_lips(dir.path()).unwrap();
    let conifer = &ecosystem.plants[1];
    assert_eq!(conifer.lips.len(), 2);
    assert_eq!((conifer.lips[0].height, conifer.lips[0].size), (5.08, 3));
    assert_eq!(conifer.lips[0].values[4], 1.0);
    assert_eq!((conifer.lips[1].height, conifer.lips[1].size), (25.5, 5));
    assert!((conifer.lips[1].values[0] - 0.2).abs() < 1e-6);
    assert_eq!(ecosystem.plants[0].lips.len(), 0);

    ecosystem.generate_lips();
    assert_eq!(ecosystem.plants[0].lips.len(), 10);
    assert_eq!(ecosystem.plants[1].lips.len(), 2);
    let terrain = example::terrain([60.0, 60.0]).unwrap();
    let scene = ResourceData::from_terrain(&terrain, &arbrume_ecosystem::Site::default()).unwrap();
    let buffers = Buffers::new(&scene, &ecosystem).unwrap();
    assert_eq!(buffers.max_lips, 10);
    let center = (41 * 41 * 10) + (20 + 41 * 20);
    assert_eq!(buffers.lips[center], 1.0);
}

#[test]
fn a_preset_keeps_its_upstream_keys() {
    let ecosystem = EcosystemData::from_json(example::SPECIES_JSON).unwrap();
    let text = ecosystem.to_json().unwrap();
    for key in [
        "ObjectsCollection",
        "longGrowthSeason",
        "radSlope",
        "dbhSlope",
        "qVal",
        "hModel",
        "allometryFile",
        "c_sl",
    ] {
        assert!(text.contains(&format!("\"{key}\"")), "{key}");
    }
    assert_eq!(EcosystemData::from_json(&text).unwrap(), ecosystem);
    let conifer = &ecosystem.plants[1];
    let height = conifer.growth_function(100.0);
    assert!(height > 10.0 && height < conifer.hmax, "{height}");
    let dbh = conifer.get_dbh(conifer.get_allom_age(height));
    assert!(dbh > 0.05 && dbh < conifer.dbh_max, "{dbh}");
    assert!(EcosystemData::from_json("{}").is_err());
}
