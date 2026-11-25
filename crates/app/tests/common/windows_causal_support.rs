use std::fs;
use std::time::Duration;

use deskr_core::ItemAvailability;
use deskr_features::persistence::DebouncedPersistence;

use super::support::{TempWorkspace, setup_live_demo_coord, tab_names, wait_and_apply};

pub fn run_live_vacated_slot_refill_then_case_rename() -> Result<(), Box<dyn std::error::Error>> {
    let ws = TempWorkspace::new()?;
    fs::write(ws.pictures_dir.join("a.png"), b"a")?;
    fs::write(ws.pictures_dir.join("c.png"), b"c")?;
    let (mut doc, media, cfg, mut coord) = setup_live_demo_coord(&ws)?;
    coord.sync_watches(&doc, &cfg)?;
    coord.reconcile_initial(&mut doc, &cfg, None, Duration::from_secs(1), 6_100)?;
    let pa = doc.state().boxes[0].tabs[0].item_ids[0];
    let pc = doc.state().boxes[0].tabs[0].item_ids[1];

    fs::rename(ws.pictures_dir.join("a.png"), ws.pictures_dir.join("b.png"))?;
    fs::rename(ws.pictures_dir.join("c.png"), ws.pictures_dir.join("a.png"))?;
    fs::rename(ws.pictures_dir.join("b.png"), ws.pictures_dir.join("B.png"))?;

    let mut persist = DebouncedPersistence::default();
    assert!(wait_and_apply(&coord, &mut doc, &cfg, &mut persist, 6_110)?);
    assert_eq!(tab_names(&doc, media.pictures_tab), vec!["a.png", "B.png"]);
    assert_eq!(doc.state().boxes[0].tabs[0].item_ids, vec![pc, pa]);
    assert!(doc.state().validate_invariants().is_ok());
    coord.stop();
    Ok(())
}

pub fn run_live_swap_plus_case_rename() -> Result<(), Box<dyn std::error::Error>> {
    let ws = TempWorkspace::new()?;
    let x = ws.user_desktop.join("x.txt");
    let y = ws.user_desktop.join("y.txt");
    let tmp = ws.user_desktop.join("tmp.txt");
    fs::write(&x, b"x")?;
    fs::write(&y, b"y")?;
    let (mut doc, _media, cfg, mut coord) = setup_live_demo_coord(&ws)?;
    coord.sync_watches(&doc, &cfg)?;
    coord.reconcile_initial(&mut doc, &cfg, None, Duration::from_secs(1), 6_200)?;
    let dx = doc.state().boxes[1].tabs[0].item_ids[0];
    let dy = doc.state().boxes[1].tabs[0].item_ids[1];

    fs::rename(&x, &tmp)?;
    fs::rename(&y, &x)?;
    fs::rename(&tmp, &y)?;
    fs::rename(&y, ws.user_desktop.join("Y.txt"))?;

    let mut persist = DebouncedPersistence::default();
    assert!(wait_and_apply(&coord, &mut doc, &cfg, &mut persist, 6_210)?);
    assert_eq!(doc.state().items[&dx].display_name, "Y.txt");
    assert_eq!(doc.state().items[&dy].display_name, "x.txt");
    assert_eq!(
        doc.state().items[&dx].availability,
        ItemAvailability::Available
    );
    assert_eq!(
        doc.state().items[&dy].availability,
        ItemAvailability::Available
    );
    assert!(doc.state().validate_invariants().is_ok());
    coord.stop();
    Ok(())
}

pub fn run_live_3file_rotation_and_case_rename() -> Result<(), Box<dyn std::error::Error>> {
    let ws = TempWorkspace::new()?;
    let (a, b, c, tmp) = (
        ws.pictures_dir.join("a.png"),
        ws.pictures_dir.join("b.png"),
        ws.pictures_dir.join("c.png"),
        ws.pictures_dir.join("rot.tmp"),
    );
    fs::write(&a, b"a")?;
    fs::write(&b, b"b")?;
    fs::write(&c, b"c")?;
    let (mut doc, media, cfg, mut coord) = setup_live_demo_coord(&ws)?;
    coord.sync_watches(&doc, &cfg)?;
    coord.reconcile_initial(&mut doc, &cfg, None, Duration::from_secs(1), 6_300)?;
    let ids = doc.state().boxes[0].tabs[0].item_ids.clone();
    let (pa, pb, pc) = (ids[0], ids[1], ids[2]);

    fs::rename(&a, &tmp)?;
    fs::rename(&c, &a)?;
    fs::rename(&b, &c)?;
    fs::rename(&tmp, &b)?;
    fs::rename(&b, ws.pictures_dir.join("B.png"))?;

    let mut persist = DebouncedPersistence::default();
    assert!(wait_and_apply(&coord, &mut doc, &cfg, &mut persist, 6_310)?);
    assert_eq!(
        tab_names(&doc, media.pictures_tab),
        vec!["a.png", "B.png", "c.png"]
    );
    assert_eq!(doc.state().boxes[0].tabs[0].item_ids, vec![pc, pa, pb]);
    assert!(doc.state().validate_invariants().is_ok());
    coord.stop();
    Ok(())
}

pub fn run_live_3file_rotation_plus_delete() -> Result<(), Box<dyn std::error::Error>> {
    let ws = TempWorkspace::new()?;
    let (a, b, c, tmp) = (
        ws.pictures_dir.join("a.png"),
        ws.pictures_dir.join("b.png"),
        ws.pictures_dir.join("c.png"),
        ws.pictures_dir.join("rot.tmp"),
    );
    fs::write(&a, b"a")?;
    fs::write(&b, b"b")?;
    fs::write(&c, b"c")?;
    let (mut doc, media, cfg, mut coord) = setup_live_demo_coord(&ws)?;
    coord.sync_watches(&doc, &cfg)?;
    coord.reconcile_initial(&mut doc, &cfg, None, Duration::from_secs(1), 6_400)?;
    let ids = doc.state().boxes[0].tabs[0].item_ids.clone();
    let (pa, pb, pc) = (ids[0], ids[1], ids[2]);

    fs::rename(&a, &tmp)?;
    fs::rename(&c, &a)?;
    fs::rename(&b, &c)?;
    fs::rename(&tmp, &b)?;
    fs::remove_file(&a)?;

    let mut persist = DebouncedPersistence::default();
    assert!(wait_and_apply(&coord, &mut doc, &cfg, &mut persist, 6_410)?);
    assert_eq!(tab_names(&doc, media.pictures_tab), vec!["b.png", "c.png"]);
    assert_eq!(doc.state().boxes[0].tabs[0].item_ids, vec![pa, pb]);
    assert!(!doc.state().items.contains_key(&pc));
    assert!(doc.state().validate_invariants().is_ok());
    coord.stop();
    Ok(())
}
