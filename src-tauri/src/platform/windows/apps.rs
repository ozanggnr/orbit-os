//! Apps of the Start menu and of the Store, and opening folders.

use std::env;
use std::fs;
use std::path::{Component, Path, PathBuf};

use super::com;
use super::discovery::discover;
use super::system_sources::SystemSources;
use crate::platform::{AppCatalog, AppEntry, IconSource, Opener, PlatformError};

/// Edge length of the icons in pixels.
const ICON_SIZE: i32 = 64;
const APPS_FOLDER: &str = r"shell:AppsFolder";
const START_MENU_MAX_DEPTH: usize = 4;
const START_MENU_MAX_ENTRIES: usize = 1_000;

pub struct Apps;
pub struct Explorer;

/// The id is a Start Menu `.lnk` path (from phase 1), the absolute path of a program that discovery found in
/// the registry or the user's programs folder (UI-9a), or a name inside `shell:AppsFolder`.
/// Control characters, quotes, and parent-dir segments never belong there. A program is started without arguments.
fn parsing_name(app_id: &str) -> Result<String, PlatformError> {
    if app_id.is_empty() || app_id.chars().any(|c| c.is_control() || c == '"') {
        return Err(PlatformError::UnsafeValue);
    }
    let path = Path::new(app_id);
    let lower = app_id.to_ascii_lowercase();
    let is_link = lower.ends_with(".lnk");
    let is_program = lower.ends_with(".exe") && path.is_file();
    if path.is_absolute()
        && (is_link || is_program)
        && !path.components().any(|c| matches!(c, Component::ParentDir))
    {
        return Ok(app_id.to_owned());
    }
    Ok(format!(r"{APPS_FOLDER}\{app_id}"))
}

/// Icon extraction also accepts validated absolute `.exe` paths registered internally by Rust's
/// running-window enumerator into `IconStore` (never supplied by the frontend, never launched here).
fn icon_parsing_name(app_id: &str) -> Result<String, PlatformError> {
    if app_id.is_empty() || app_id.chars().any(|c| c.is_control() || c == '"') {
        return Err(PlatformError::UnsafeValue);
    }
    let path = Path::new(app_id);
    if path.is_absolute()
        && app_id.to_ascii_lowercase().ends_with(".exe")
        && !path.components().any(|c| matches!(c, Component::ParentDir))
    {
        return Ok(app_id.to_owned());
    }
    parsing_name(app_id)
}

/// With a trailing separator Windows cannot pick a program that has the folder's name.
fn folder_target(folder: &Path) -> String {
    let text = folder.to_string_lossy();
    format!(r"{}\", text.trim_end_matches('\\'))
}

pub(super) fn start_menu_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for var in ["APPDATA", "ProgramData"] {
        if let Some(base) = env::var_os(var) {
            let dir = PathBuf::from(base)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs");
            if dir.is_dir() {
                roots.push(dir);
            }
        }
    }
    roots
}

fn collect_shortcuts(roots: &[PathBuf]) -> Vec<AppEntry> {
    shortcut_files(roots)
        .into_iter()
        .filter_map(|path| {
            let name = path.file_stem()?.to_string_lossy().into_owned();
            Some(AppEntry {
                id: path.to_string_lossy().into_owned(),
                name,
            })
        })
        .collect()
}

/// Every `.lnk` file below the roots, breadth first, within the depth and count limits.
pub(super) fn shortcut_files(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut queue: Vec<(PathBuf, usize)> = roots.iter().map(|r| (r.clone(), 0)).collect();
    let mut entries = Vec::new();
    let mut index = 0;
    while index < queue.len() && entries.len() < START_MENU_MAX_ENTRIES {
        let (dir, depth) = queue[index].clone();
        index += 1;
        let Ok(read) = fs::read_dir(&dir) else {
            continue;
        };
        for item in read.flatten() {
            let Ok(meta) = item.metadata() else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let path = item.path();
            if meta.is_dir() {
                if depth < START_MENU_MAX_DEPTH {
                    queue.push((path, depth + 1));
                }
                continue;
            }
            if !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
            {
                continue;
            }
            entries.push(path);
            if entries.len() >= START_MENU_MAX_ENTRIES {
                break;
            }
        }
    }
    entries
}

impl AppCatalog for Apps {
    fn list_fast(&self) -> Result<Vec<AppEntry>, PlatformError> {
        Ok(collect_shortcuts(&start_menu_roots()))
    }

    fn list(&self) -> Result<Vec<AppEntry>, PlatformError> {
        Ok(discover(&SystemSources))
    }

    fn launch(&self, id: &str) -> Result<(), PlatformError> {
        com::open(&parsing_name(id)?)
    }
}

impl IconSource for Apps {
    fn png(&self, app_id: &str) -> Result<Vec<u8>, PlatformError> {
        let image = com::icon(&icon_parsing_name(app_id)?, ICON_SIZE)?;
        encode_png(image)
    }
}

impl Opener for Explorer {
    fn open_folder(&self, folder: &Path) -> Result<(), PlatformError> {
        com::open(&folder_target(folder))
    }

    fn reveal(&self, folder: &Path) -> Result<(), PlatformError> {
        com::select_in_explorer(&folder.to_string_lossy())
    }

    fn open_https_url(&self, url: &str) -> Result<(), PlatformError> {
        if !url.starts_with("https://")
            || url.len() > 2_048
            || url
                .chars()
                .any(|c| c.is_control() || c == '"' || c.is_whitespace())
        {
            return Err(PlatformError::UnsafeValue);
        }
        let parsed = url::Url::parse(url).map_err(|_| PlatformError::UnsafeValue)?;
        if parsed.scheme() != "https"
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.host_str().is_none()
        {
            return Err(PlatformError::UnsafeValue);
        }
        com::open(parsed.as_str())
    }
}

/// Windows gives blue-green-red with premultiplied alpha; PNG wants straight red-green-blue.
///
/// A legacy icon has no alpha channel: the shell hands it over with alpha 0 everywhere (colour data only) or
/// with alpha 255 everywhere, and its background is black. Treating those pixels as opaque turns the icon into a
/// black square, so black pixels that touch the border of such a bitmap are made transparent. Black inside the
/// picture stays, because it is part of the drawing.
fn to_rgba(pixels: &mut [u8], width: usize) {
    let (cells, _) = pixels.as_chunks_mut::<4>();
    let has_alpha = cells.iter().any(|pixel| pixel[3] != 0);
    let all_opaque = cells.iter().all(|pixel| pixel[3] == u8::MAX);
    for pixel in cells.iter_mut() {
        pixel.swap(0, 2);
        if !has_alpha {
            pixel[3] = u8::MAX;
            continue;
        }
        let alpha = u16::from(pixel[3]);
        if alpha == 0 || alpha == 255 {
            continue;
        }
        for channel in &mut pixel[..3] {
            let straight = (u16::from(*channel) * 255 + alpha / 2) / alpha;
            *channel = u8::try_from(straight).unwrap_or(u8::MAX);
        }
    }
    if !has_alpha || all_opaque {
        clear_black_background(cells, width);
    }
}

/// Makes the pure-black pixels that are connected to the border transparent, when most of the border is black.
fn clear_black_background(cells: &mut [[u8; 4]], width: usize) {
    if width == 0 || cells.len() < width * 2 || !cells.len().is_multiple_of(width) {
        return;
    }
    let height = cells.len() / width;
    let is_black = |cell: &[u8; 4]| cell[0] == 0 && cell[1] == 0 && cell[2] == 0;
    let border: Vec<usize> = (0..cells.len())
        .filter(|index| {
            let (x, y) = (index % width, index / width);
            x == 0 || y == 0 || x == width - 1 || y == height - 1
        })
        .collect();
    let black_border = border
        .iter()
        .filter(|index| is_black(&cells[**index]))
        .count();
    if black_border * 10 < border.len() * 9 {
        return;
    }
    let mut stack: Vec<usize> = border
        .into_iter()
        .filter(|index| is_black(&cells[*index]))
        .collect();
    while let Some(index) = stack.pop() {
        if cells[index][3] == 0 || !is_black(&cells[index]) {
            continue;
        }
        cells[index][3] = 0;
        let (x, y) = (index % width, index / width);
        let neighbours = [
            (x > 0).then(|| index - 1),
            (x + 1 < width).then(|| index + 1),
            (y > 0).then(|| index - width),
            (y + 1 < height).then(|| index + width),
        ];
        stack.extend(
            neighbours
                .into_iter()
                .flatten()
                .filter(|n| cells[*n][3] != 0 && is_black(&cells[*n])),
        );
    }
}

fn encode_png(mut image: com::Bitmap) -> Result<Vec<u8>, PlatformError> {
    let width = usize::try_from(image.width).unwrap_or(0);
    to_rgba(&mut image.pixels, width);
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&image.pixels))
        .map_err(|_| PlatformError::Refused)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_reordered_and_unpremultiplied() {
        let mut pixels = vec![0, 64, 128, 128, 1, 2, 3, 255, 0, 0, 0, 0];
        to_rgba(&mut pixels, 3);
        assert_eq!(pixels, [255, 128, 0, 128, 3, 2, 1, 255, 0, 0, 0, 0]);
        let mut opaque = vec![1, 2, 3, 0];
        to_rgba(&mut opaque, 1);
        assert_eq!(opaque, [3, 2, 1, 255]);
    }

    /// A 5 x 5 bitmap, blue-green-red-alpha: a black border, a coloured ring and a black pixel in the middle.
    fn legacy_bitmap(alpha: u8) -> Vec<u8> {
        let mut pixels = Vec::new();
        for y in 0..5_usize {
            for x in 0..5_usize {
                let ring = (1..=3).contains(&x) && (1..=3).contains(&y);
                let centre = x == 2 && y == 2;
                if ring && !centre {
                    pixels.extend([40, 120, 220, alpha]);
                } else {
                    pixels.extend([0, 0, 0, alpha]);
                }
            }
        }
        pixels
    }

    fn alpha_at(pixels: &[u8], x: usize, y: usize) -> u8 {
        pixels[(y * 5 + x) * 4 + 3]
    }

    #[test]
    fn a_legacy_icon_with_zero_alpha_keeps_its_colours_and_loses_its_black_background() {
        let mut pixels = legacy_bitmap(0);
        to_rgba(&mut pixels, 5);
        assert_eq!(alpha_at(&pixels, 0, 0), 0, "the corner is background");
        assert_eq!(alpha_at(&pixels, 4, 2), 0, "the edge is background");
        assert_eq!(alpha_at(&pixels, 1, 1), 255, "the drawing is opaque");
        assert_eq!(
            alpha_at(&pixels, 2, 2),
            255,
            "black inside the drawing stays"
        );
        assert_eq!(&pixels[(5 + 1) * 4..(5 + 1) * 4 + 3], [220, 120, 40]);
    }

    #[test]
    fn an_opaque_bitmap_with_a_black_border_loses_the_border_only() {
        let mut pixels = legacy_bitmap(255);
        to_rgba(&mut pixels, 5);
        assert_eq!(alpha_at(&pixels, 0, 0), 0);
        assert_eq!(alpha_at(&pixels, 2, 2), 255);
    }

    #[test]
    fn an_opaque_icon_without_a_black_border_is_left_alone() {
        let mut pixels: Vec<u8> = (0..25).flat_map(|_| [10, 200, 90, 255]).collect();
        to_rgba(&mut pixels, 5);
        assert!(pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| p[3] == 255 && p[..3] == [90, 200, 10]));
    }

    #[test]
    fn premultiplied_colours_are_undone_and_full_transparency_stays() {
        let mut pixels = vec![32, 64, 128, 128, 0, 0, 0, 0];
        to_rgba(&mut pixels, 2);
        assert_eq!(pixels, [255, 128, 64, 128, 0, 0, 0, 0]);
    }

    #[test]
    fn ids_and_folders_are_made_safe() {
        assert_eq!(
            parsing_name("A.B!App").unwrap(),
            r"shell:AppsFolder\A.B!App"
        );
        assert_eq!(
            parsing_name(r"C:\Start\Code.lnk").unwrap(),
            r"C:\Start\Code.lnk"
        );
        for bad in ["", "a\"b", "a\nb"] {
            assert_eq!(parsing_name(bad), Err(PlatformError::UnsafeValue));
        }
        assert_eq!(folder_target(Path::new(r"C:\a\b")), r"C:\a\b\");
    }

    #[test]
    fn start_menu_collects_lnk_shortcuts_only() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("Sub");
        fs::create_dir(&nested).unwrap();
        fs::write(dir.path().join("Code.lnk"), b"").unwrap();
        fs::write(nested.join("Terminal.LNK"), b"").unwrap();
        fs::write(dir.path().join("Notes.txt"), b"").unwrap();

        let entries = collect_shortcuts(&[dir.path().to_path_buf()]);
        let mut names: Vec<String> = entries.into_iter().map(|e| e.name).collect();
        names.sort();
        assert_eq!(names, ["Code", "Terminal"]);
    }

    /// Survey of every icon the extractor yields on this machine (UI-8a). It launches nothing. It prints counts
    /// and the stable key of each failing icon, never a name, and writes the PNGs to the folder in
    /// `ORBIT_ICON_SURVEY_DIR` when that is set. Run with `cargo test icon_survey -- --ignored --nocapture`.
    #[test]
    #[ignore = "reads the apps and icons of this machine"]
    fn icon_survey() {
        use std::collections::BTreeMap;
        let apps = Apps.list().unwrap();
        let directory = std::env::var_os("ORBIT_ICON_SURVEY_DIR").map(std::path::PathBuf::from);
        let mut classes: BTreeMap<&str, usize> = BTreeMap::new();
        for app in &apps {
            let Ok(parsing) = icon_parsing_name(&app.id) else {
                *classes.entry("no parsing name").or_default() += 1;
                continue;
            };
            let Ok(raw) = com::icon(&parsing, ICON_SIZE) else {
                *classes.entry("extraction failed").or_default() += 1;
                continue;
            };
            let (raw_zero, raw_full) = raw
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .fold((true, true), |(zero, full), p| {
                    (zero && p[3] == 0, full && p[3] == 255)
                });
            let colour_under_zero_alpha = raw
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[3] == 0 && p[..3] != [0, 0, 0]);
            let edge = raw.width.max(raw.height);
            let png = encode_png(raw).unwrap();
            let stats = survey_stats(&png);
            let class = if raw_zero {
                "raw alpha all zero"
            } else if raw_full {
                "raw alpha all 255 (no alpha channel)"
            } else if stats.opaque_share < 0.08 {
                "coverage below 8%"
            } else if stats.near_black_share > 0.9 {
                "near-black silhouette"
            } else if stats.variance < 40.0 {
                "near-uniform colour"
            } else {
                "usable"
            };
            *classes.entry(class).or_default() += 1;
            if colour_under_zero_alpha {
                *classes
                    .entry("(note) colour data under zero alpha")
                    .or_default() += 1;
            }
            if edge < 48 {
                *classes.entry("(note) smaller than 48 px").or_default() += 1;
            }
            let key = crate::icons::stable_hash(&app.id);
            if stats.near_black_share > 0.5 {
                *classes
                    .entry("(note) more than half of the opaque pixels near-black")
                    .or_default() += 1;
            }
            if stats.mean_luminance < 60.0 {
                *classes.entry("(note) mean luminance below 60").or_default() += 1;
            }
            for word in ["Explorer", "Cline", "Unity Hub"] {
                if app.name.contains(word) {
                    println!("probe {word}: opaque {:.2} near-black {:.2} mean {:.0} variance {:.0} class {class}", stats.opaque_share, stats.near_black_share, stats.mean_luminance, stats.variance);
                }
            }
            if class != "usable" {
                println!("{class}: key {key}");
            }
            if let Some(directory) = &directory {
                let _ = fs::create_dir_all(directory);
                let _ = fs::write(directory.join(format!("{key}.png")), &png);
            }
        }
        println!("apps listed: {}", apps.len());
        for (class, count) in classes {
            println!("{count:5}  {class}");
        }
    }

    struct SurveyStats {
        mean_luminance: f64,
        opaque_share: f64,
        near_black_share: f64,
        variance: f64,
    }

    fn survey_stats(png_bytes: &[u8]) -> SurveyStats {
        let mut reader = png::Decoder::new(std::io::Cursor::new(png_bytes))
            .read_info()
            .unwrap();
        let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buffer).unwrap();
        buffer.truncate(info.buffer_size());
        let total = (buffer.len() / 4).max(1) as f64;
        let opaque: Vec<&[u8; 4]> = buffer
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] >= 128)
            .collect();
        let luminance = |p: &[u8; 4]| {
            0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2])
        };
        let count = opaque.len().max(1) as f64;
        let mean = opaque.iter().map(|p| luminance(p)).sum::<f64>() / count;
        let variance = opaque
            .iter()
            .map(|p| (luminance(p) - mean).powi(2))
            .sum::<f64>()
            / count;
        let near_black = opaque.iter().filter(|p| luminance(p) < 24.0).count() as f64 / count;
        SurveyStats {
            mean_luminance: mean,
            opaque_share: opaque.len() as f64 / total,
            near_black_share: near_black,
            variance,
        }
    }

    /// Reads the real apps of this machine. Run with `cargo test -- --ignored`.
    #[test]
    #[ignore = "reads the Start menu of this machine"]
    fn the_real_apps_folder_lists_apps_with_icons() {
        let fast = Apps.list_fast().unwrap();
        assert!(!fast.is_empty());
        let apps = Apps.list().unwrap();
        assert!(!apps.is_empty());
        let png = Apps.png(&apps[0].id).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
    }
}
