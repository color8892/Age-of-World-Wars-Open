//! Explicitly scheduled stability/reload acceptance, not ordinary targeted CI.
//! The default is 30 simulated days; 90 extends the same two proven branches
//! only after checkpoint 30 passes. No native numerical-fidelity claim follows.
#![cfg(feature = "real-data-tests")]
use aoww_core::sim::equipment_inventory::equipment_lot_origins_valid;
use aoww_core::sim::equipment_inventory::full_world_batch_properties_valid;
use aoww_core::sim::naval_ships::named_counts;
use aoww_core::sim::test_runtime::aircraft_origins_valid;
use aoww_core::sim::{WarMode, World};
use aoww_core::testkit::scenarios::full_aircraft_batch_properties_valid;
use aoww_core::testkit::steps::service_source;
use aoww_sim_naval_air::repair_ship_fuel::repair_ship_fuel_valid;
use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};

const CONTROL_THREADS: usize = 8;
const RELOAD_THREADS: usize = 1;

fn progress(message: impl std::fmt::Display) {
    println!("{message}");
    std::io::stdout().flush().expect("flush stability progress");
}
fn requested_days() -> u32 {
    match std::env::var("AOWW_STABILITY_DAYS") {
        Err(std::env::VarError::NotPresent) => 30,
        Ok(value) => match value.as_str() {
            "30" => 30,
            "90" => 90,
            _ => panic!("AOWW_STABILITY_DAYS must be exactly 30 or 90"),
        },
        Err(error) => panic!("invalid AOWW_STABILITY_DAYS: {error}"),
    }
}
fn write_report(path: Option<&Path>, report: &Value, nonce: &str) {
    let Some(path) = path else {
        return;
    };
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).expect("create requested ignored report directory");
    }
    let tmp = path.with_extension(format!("json.tmp-{nonce}"));
    let mut file = std::fs::File::create(&tmp).expect("create stability report staging file");
    file.write_all(&serde_json::to_vec_pretty(report).unwrap()).expect("write stability report staging file");
    file.flush().expect("flush stability report");
    file.sync_all().expect("sync stability report checkpoint");
    drop(file);
    std::fs::rename(&tmp, path).expect("publish stability progress report");
}
fn nonnegative_i32(values: &[i32], name: &str, context: &str) -> Value {
    if let Some((owner, value)) = values.iter().enumerate().find(|(_, value)| **value < 0) {
        panic!("{context}: negative physical {name} owner={owner} value={value}");
    }
    json!({"minimum":values.iter().min().copied().unwrap_or(0),"total":values.iter().map(|&v|v as i128).sum::<i128>().to_string(),"negative_count":0})
}
fn nonnegative_i64(values: impl Iterator<Item = i64>, name: &str, context: &str) -> Value {
    let mut min = None::<i64>;
    let mut total = 0i128;
    for (index, value) in values.enumerate() {
        assert!(value >= 0, "{context}: negative physical {name} index={index} value={value}");
        min = Some(min.map_or(value, |old| old.min(value)));
        total += value as i128;
    }
    json!({"minimum":min.unwrap_or(0),"total":total.to_string(),"negative_count":0})
}
fn inspect_and_save(world: &mut World, path: &Path, branch: &str, completed: u32) -> (Value, Vec<u8>) {
    let context = format!("{branch} completed={completed} day={}", world.day);
    let fuel = nonnegative_i64(world.pools.fuel.iter().copied(), "fuel", &context);
    let convoys = nonnegative_i32(&world.pools.convoys, "convoys", &context);
    let ships = nonnegative_i32(&world.pools.ships, "surface ships", &context);
    let submarines = nonnegative_i32(&world.pools.submarines, "submarines", &context);
    let stock = nonnegative_i64(world.equipment.stockpiles.iter().flatten().copied(), "land stock", &context);
    let captured = nonnegative_i64(world.equipment.captured.iter().flatten().copied(), "captured land stock", &context);
    let trains = nonnegative_i64(world.equipment.train_stockpiles.iter().copied(), "trains", &context);
    let aircraft = json!({"fighters":nonnegative_i32(&world.pools.fighters,"fighters",&context),
        "cas":nonnegative_i32(&world.pools.cas,"CAS",&context),"bombers":nonnegative_i32(&world.pools.bombers,"bombers",&context),
        "scouts":nonnegative_i32(&world.pools.scouts,"scouts",&context),"transports":nonnegative_i32(&world.pools.transports,"transports",&context)});
    // These are the implementation's existing physical contracts. Native UI
    // surplus/deficit, production balance, resource demand and signed political
    // modifiers are deliberately not subjected to a guessed nonnegative bound.
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(world), "{context}: named equipment subset/identity");
    assert!(full_world_batch_properties_valid(world), "{context}: equipment physical batch properties");
    assert!(equipment_lot_origins_valid(world), "{context}: equipment origin ledger");
    assert!(aoww_core::testkit::scenarios::train_inventory_valid(world), "{context}: named train subset/origins");
    assert!(aoww_core::testkit::scenarios::unit_fuel_valid(world), "{context}: army/fleet fuel identity and conservation");
    assert!(repair_ship_fuel_valid(world), "{context}: independent ship fuel conservation");
    assert!(
        aoww_sim_land::unit_fuel::activity::naval_fuel_activity_references_valid(world),
        "{context}: per-hull hourly fuel receipt references"
    );
    assert!(full_aircraft_batch_properties_valid(world), "{context}: aircraft batch properties");
    assert!(aircraft_origins_valid(world), "{context}: aircraft origin ledger");
    world
        .air
        .air_service
        .aircraft_service
        .check_invariants(&service_source(world))
        .unwrap_or_else(|error| panic!("{context}: aircraft physical ledger: {error}"));
    let violations = world.naval.runtime.validate();
    assert!(violations.is_empty(), "{context}: named hull runtime: {violations:?}");
    let named = named_counts(world);
    for (owner, row) in named.iter().enumerate() {
        assert!(
            row.capitals as u64 + row.screens as u64 <= world.pools.ships[owner] as u64,
            "{context}: named surface hulls exceed owner {owner} aggregate"
        );
        assert!(
            row.submarines as u64 <= world.pools.submarines[owner] as u64,
            "{context}: named submarines exceed owner {owner} aggregate"
        );
    }
    let checksum = aoww_core::sim::world_day::checksum(world);
    // Public save_to writes the full current Header and invokes the whole
    // state walker/codec guards, including physical voyage and role ledgers.
    aoww_core::sim::save_state::save_to(world, path)
        .unwrap_or_else(|error| panic!("{context}: complete Header save validation failed: {error}"));
    assert_eq!(aoww_core::sim::world_day::checksum(world), checksum, "{context}: save writer changed World");
    let bytes = std::fs::read(path).expect("read complete stability save bytes");
    assert!(!bytes.is_empty());
    let (year, month, day) = aoww_core::sim::world_day::date(world);
    let summary = json!({"branch":branch,"completed_days":completed,"day":world.day,
        "date":format!("{year:04}-{month:02}-{day:02}"),"divisions":world.divisions.len(),"checksum":format!("{checksum:016x}"),
        "physical_nonnegative":{"fuel":fuel,"convoys":convoys,"ships":ships,"submarines":submarines,"land_stock":stock,"captured_stock":captured,"trains":trains,"aircraft":aircraft},
        "checks":{"complete_header_writer":true,"writer_pure":true,"named_equipment_subset":true,"equipment_properties_and_origins":true,
            "named_train_subset":true,"army_fleet_and_independent_ship_fuel_conservation":true,"hourly_hull_fuel_receipts":true,
            "aircraft_model_subset_properties_and_origins":true,"named_hull_runtime_and_subset":true},"save_bytes":bytes.len()});
    (summary, bytes)
}
fn same_bytes(control: &[u8], resumed: &[u8], completed: u32) {
    if control != resumed {
        let first = control.iter().zip(resumed).position(|(a, b)| a != b).unwrap_or(control.len().min(resumed.len()));
        panic!(
            "stability day {completed}: complete Header bytes differ; first_offset={first} control_length={} reload_length={} control_byte={:?} reload_byte={:?}",
            control.len(),
            resumed.len(),
            control.get(first),
            resumed.get(first)
        );
    }
}

#[test]
#[ignore = "explicit scheduled 30-day stability and reload acceptance"]
fn native_stability_30_day_reload_acceptance() {
    let requested = requested_days();
    let report_path = std::env::var_os("AOWW_STABILITY_REPORT").map(PathBuf::from);
    let nonce =
        format!("{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos());
    let control_file = std::env::temp_dir().join(format!("aoww-stability-control-{nonce}.aoww"));
    let resumed_file = std::env::temp_dir().join(format!("aoww-stability-reload-{nonce}.aoww"));
    let mut report = json!({"state":"RUNNING","requested_days":requested,"threads":CONTROL_THREADS,
        "reload_threads":RELOAD_THREADS,"mode":"Dynamic",
        "reload_at_completed_day":15,"completed_control_days":0,"completed_reload_simulation_days":0,
        "checkpoint30":{"state":"PENDING"},"daily":[],"reload_initial_match":null,
        "temporary_save_paths":{"control":control_file,"reload":resumed_file},
        "scope":"Scheduled stability and physical invariant/reload acceptance; not native formula calibration or 365/1100-day acceptance",
        "unbounded_fields_not_asserted":["equipment surplus/deficit and daily production balance","resource trade/demand balance","political power and signed modifiers","arbitrary production or stock growth ceilings"]});
    write_report(report_path.as_deref(), &report, &nonce);
    progress(format!(
        "STABILITY_START requested_days={requested} threads={CONTROL_THREADS} reload_threads={RELOAD_THREADS} reload_day=15 state=RUNNING"
    ));
    let pool = rayon::ThreadPoolBuilder::new().num_threads(CONTROL_THREADS).build().expect("stability control pool");
    // Advance the two worlds in sequence. A fresh single-worker reload
    // checks the parallel scheduler against the serial path every day.
    let reload_pool = rayon::ThreadPoolBuilder::new().num_threads(RELOAD_THREADS).build().expect("stability reload pool");
    pool.install(|| {
        let (mut control,_)=aoww_core::testkit::real_world(WarMode::Historical).expect("scheduled native stability requires installed game data");
        let initial_day=control.day;report["initial_day"]=json!(initial_day);
        progress(format!("STABILITY_INITIALIZED day={} date={:?} divisions={} checksum={:016x}",control.day,aoww_core::sim::world_day::date(&control),control.divisions.len(),aoww_core::sim::world_day::checksum(&control)));
        let (initial,_)=inspect_and_save(&mut control,&control_file,"control-initial",0);report["initial"]=initial;
        write_report(report_path.as_deref(),&report,&nonce);
        let mut resumed=None::<World>;
        for completed in 1..=requested {
            report["day_in_progress"]=json!(completed);write_report(report_path.as_deref(),&report,&nonce);
            progress(format!("STABILITY_BEGIN branch=control completed_day={completed}/{requested} from_day={} date={:?}",control.day,aoww_core::sim::world_day::date(&control)));
            aoww_core::sim::world_day::try_step_day(&mut control).unwrap_or_else(|error|panic!("control completed_day={completed}: step_day failed: {error}"));
            assert_eq!(control.day,initial_day+completed,"control advances exactly one day");
            let (summary,bytes)=inspect_and_save(&mut control,&control_file,"control",completed);
            let mut branch_match=None;
            if completed==15 {
                progress("STABILITY_RELOAD_BEGIN fresh_initial_dynamic_world then load complete day15 Header");
                // The testkit returns an independent pristine Dynamic seed;
                // no control World runtime is cloned to construct this branch.
                let mut fresh = reload_pool.install(|| {
                    let (mut fresh, _) = aoww_core::testkit::real_world(WarMode::Historical).expect("fresh native reload initialization requires data");
                    assert_eq!(fresh.day, initial_day, "reload destination starts at the original seed day");
                    aoww_core::sim::save_state::load_from(&mut fresh, &control_file).expect("load actual day15 save into fresh initial World");
                    fresh
                });
                assert_eq!(fresh.day,control.day);assert_eq!(aoww_core::sim::world_day::checksum(&fresh),aoww_core::sim::world_day::checksum(&control),"day15 initial reload checksum");
                let (reload_summary,reload_bytes)=inspect_and_save(&mut fresh,&resumed_file,"reload-initial",completed);
                same_bytes(&bytes,&reload_bytes,completed);
                report["reload_initial_match"]=json!({"completed_day":15,"checksum_equal":true,"complete_header_bytes_equal":true,"summary":reload_summary});
                branch_match=Some(json!({"phase":"fresh_load","checksum_equal":true,"complete_header_bytes_equal":true}));
                resumed=Some(fresh);
                progress("STABILITY_RELOAD_MATCH day15 checksum_equal=true complete_header_bytes_equal=true");
            }else if let Some(reload)=resumed.as_mut() {
                progress(format!("STABILITY_BEGIN branch=reload completed_day={completed}/{requested} from_day={} date={:?}",reload.day,aoww_core::sim::world_day::date(reload)));
                reload_pool.install(|| aoww_core::sim::world_day::try_step_day(reload))
                    .unwrap_or_else(|error|panic!("reload completed_day={completed}: step_day failed: {error}"));
                assert_eq!(reload.day,control.day,"reload day aligns with uninterrupted branch");
                let (reload_summary,reload_bytes)=inspect_and_save(reload,&resumed_file,"reload",completed);
                assert_eq!(aoww_core::sim::world_day::checksum(reload),aoww_core::sim::world_day::checksum(&control),"day {completed}: uninterrupted/reload checksum differs");
                same_bytes(&bytes,&reload_bytes,completed);
                branch_match=Some(json!({"phase":"continued_simulation","checksum_equal":true,"complete_header_bytes_equal":true,"summary":reload_summary}));
            }
            progress(format!("STABILITY_DAY_PASS {summary} reload_state={}",if branch_match.is_some() {"matched"}else{"not_yet_loaded"}));
            report["daily"].as_array_mut().unwrap().push(json!({"completed_day":completed,"control":summary,"reload_match":branch_match}));
            report["completed_control_days"]=json!(completed);report["completed_reload_simulation_days"]=json!(completed.saturating_sub(15));
            report["day_in_progress"]=Value::Null;
            if completed==30 {
                assert!(resumed.is_some());
                let (y, m, d) = aoww_core::sim::world_day::date(&control);
                report["checkpoint30"]=json!({"state":"PASS","control_days":30,"reload_simulation_days":15,"day15_fresh_load_match":true,
                    "daily_post_reload_checksum_and_bytes_equal":true,"date":format!("{:04}-{:02}-{:02}",y,m,d),"checksum":format!("{:016x}",aoww_core::sim::world_day::checksum(&control))});
                // This checkpoint is durable before a requested 90-day
                // extension. Global state remains RUNNING until final cleanup.
                write_report(report_path.as_deref(),&report,&nonce);
                progress(format!("STABILITY_CHECKPOINT30_PASS control_days=30 reload_simulation_days=15 requested_days={requested} overall_state=RUNNING"));
            }
            write_report(report_path.as_deref(),&report,&nonce);
        }
        assert_eq!(control.day,initial_day+requested);assert_eq!(report["checkpoint30"]["state"],"PASS");
        assert_eq!(resumed.as_ref().unwrap().day,control.day);
        std::fs::remove_file(&control_file).expect("remove owned final control temporary save");
        std::fs::remove_file(&resumed_file).expect("remove owned final reload temporary save");
        report["state"]=json!("PASS");report["final_checksum"]=json!(format!("{:016x}",aoww_core::sim::world_day::checksum(&control)));report["temporary_saves_removed"]=json!(true);
        write_report(report_path.as_deref(),&report,&nonce);
        progress(format!("STABILITY_FINAL_PASS requested_days={requested} control_days={requested} reload_simulation_days={} checksum={:016x}",requested-15,aoww_core::sim::world_day::checksum(&control)));
    });
}

/// Explicit local regression for the complete day25 snapshot retained when
/// stability first found daily wreck cleanup leaving stale reserve identities.
#[test]
#[ignore = "requires explicitly retained stability boundary save"]
fn native_stability_saved_boundary_survives_fallen_cleanup_and_fresh_reload() {
    let input = std::env::var_os("AOWW_STABILITY_REPRO_SAVE").expect("explicit retained boundary save path");
    let pool = rayon::ThreadPoolBuilder::new().num_threads(CONTROL_THREADS).build().unwrap();
    pool.install(|| {
        let (mut w, _) = aoww_core::testkit::real_world(WarMode::Historical).expect("native data required");
        aoww_core::sim::save_state::load_from(&mut w, Path::new(&input)).expect("load retained pre-failure full save");
        assert_eq!(w.day, 25, "this regression targets the observed day25 boundary");
        let _nonce =
            format!("{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos());
        let path = aoww_core::testkit::TempSave::new("fallen-boundary");
        aoww_core::sim::world_day::try_step_day(&mut w).expect("advance actual day26 casualty boundary");
        let (_, bytes) = inspect_and_save(&mut w, &path, "retained-day26", 26);
        let (mut fresh, _) = aoww_core::testkit::real_world(WarMode::Historical).unwrap();
        aoww_core::sim::save_state::load_from(&mut fresh, &path).expect("fresh public load of repaired boundary");
        assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&fresh));
        let (_, loaded) = inspect_and_save(&mut fresh, &path, "retained-day26-reloaded", 26);
        same_bytes(&bytes, &loaded, 26);
        aoww_core::sim::world_day::try_step_day(&mut w).unwrap();
        aoww_core::sim::world_day::try_step_day(&mut fresh).unwrap();
        let (_, bytes) = inspect_and_save(&mut w, &path, "retained-day27", 27);
        let (_, loaded) = inspect_and_save(&mut fresh, &path, "retained-day27-reloaded", 27);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&fresh));
        same_bytes(&bytes, &loaded, 27);
    });
}
