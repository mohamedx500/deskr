use super::*;
use crate::Config;

#[test]
fn wallpaper_config_validates_bounds_and_roundtrips_toml() {
    let mut cfg = Config::default();
    assert_eq!(cfg.wallpaper.mode, WallpaperMode::Disabled);
    cfg.wallpaper.mode = WallpaperMode::Slideshow;
    cfg.wallpaper.schedule = SlideshowSchedule::IntervalSecs(300);
    cfg.wallpaper.fit = WallpaperPosition::Fit;
    cfg.wallpaper.background_rgb = 0x1E293B;
    let toml = cfg.to_toml_string().expect("serialize");
    let parsed = Config::parse_and_validate(&toml).expect("parse");
    assert_eq!(parsed.wallpaper, cfg.wallpaper);

    let mut bad = cfg.clone();
    bad.wallpaper.schedule = SlideshowSchedule::IntervalSecs(10);
    assert!(bad.validate().is_err());

    let mut bad_hours = cfg.clone();
    bad_hours.wallpaper.day_start_hour = 12;
    bad_hours.wallpaper.night_start_hour = 12;
    assert!(bad_hours.validate().is_err());

    let mut bad_tod = cfg.clone();
    bad_tod.wallpaper.schedule = SlideshowSchedule::TimeOfDayHours(vec![24]);
    assert!(bad_tod.validate().is_err());

    let mut bad_path = cfg;
    bad_path
        .wallpaper
        .imported_images
        .push(r"sub\..\wall.png".into());
    assert!(bad_path.validate().is_err());
    bad_path.wallpaper.imported_images.clear();
    bad_path.wallpaper.default_image = Some("../escape.jpg".into());
    assert!(bad_path.validate().is_err());
}

#[test]
fn local_wall_time_day_night_and_boundary_math_handles_wraparound() {
    let morning = LocalWallTime {
        hour: 6,
        minute: 59,
        second: 30,
    };
    assert!(!morning.is_daytime(7, 19));
    assert_eq!(morning.secs_until_hour(7), 30);

    let noon = LocalWallTime {
        hour: 12,
        minute: 0,
        second: 0,
    };
    assert!(noon.is_daytime(7, 19));
    assert_eq!(noon.secs_until_hour(12), 86_400);
    assert_eq!(noon.secs_until_next_hour_in(&[8, 18, 22]), Some(6 * 3600));

    let late = LocalWallTime {
        hour: 23,
        minute: 30,
        second: 0,
    };
    assert_eq!(
        late.secs_until_next_hour_in(&[7, 19]),
        Some(7 * 3600 + 1800)
    );
    // Inverted schedule (e.g., night shift day=20..06).
    assert!(late.is_daytime(20, 6));
    assert!(!noon.is_daytime(20, 6));
}

#[test]
fn supported_wallpaper_extensions_are_case_insensitive() {
    assert!(is_supported_wallpaper_extension("C:\\wall\\lake.JPG"));
    assert!(is_supported_wallpaper_extension("photo.webp"));
    assert!(is_supported_wallpaper_extension("scan.tiff"));
    assert!(!is_supported_wallpaper_extension("video.mp4"));
    assert!(!is_supported_wallpaper_extension("no_ext"));
}
