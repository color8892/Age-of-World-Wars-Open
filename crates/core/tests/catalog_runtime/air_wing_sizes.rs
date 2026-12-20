#[cfg(test)]
use crate::units_data::{AirWingBase, AirWingUnits};
#[cfg(test)]
use crate::{equipment::EquipmentData, pdx};

#[cfg(test)]
mod tests {
    use super::{AirWingBase, AirWingUnits, EquipmentData, pdx};
    fn data(source: &str) -> AirWingUnits {
        let mut d = AirWingUnits::default();
        let b = pdx::parse(source).0;
        for i in &b.items {
            d.record(i.key.unwrap(), i.value.as_block().unwrap());
        }
        d
    }
    #[test]
    fn air_unit_sizes_use_model_primary_type_and_each_explicit_platform() {
        let d = data(
            "fighter={type=fighter need={plane=1} land_air_wing_size=100 carrier_air_wing_size=10 submarine_carrier_air_wing_size=3 mega_carrier_air_wing_size=5} scout={type=scout_plane need={plane=1} land_air_wing_size=10}",
        );
        let e = EquipmentData::default();
        let fighter = vec!["fighter".into()];
        let scout = vec!["scout_plane".into()];
        for (base, n) in
            [(AirWingBase::Land, 100), (AirWingBase::Carrier, 10), (AirWingBase::SubmarineCarrier, 3), (AirWingBase::MegaCarrier, 5)]
        {
            assert_eq!(d.capacity(&e, "plane", &fighter, base), Ok(Some(n)));
        }
        assert_eq!(d.capacity(&e, "plane", &scout, AirWingBase::Land), Ok(Some(10)));
        assert!(d.capacity(&e, "other_model", &fighter, AirWingBase::Land).is_err());
        assert!(d.capacity(&e, "plane", &scout, AirWingBase::Carrier).is_err());
        assert_eq!(AirWingUnits::default().capacity(&e, "unknown", &[], AirWingBase::Carrier), Ok(None));
    }
    #[test]
    fn air_unit_sizes_refuse_invalid_duplicate_and_ambiguous_declarations() {
        let e = EquipmentData::default();
        let types = vec!["fighter".into()];
        for value in ["0", "-1", "1.5", "bad", "{}", "4294967296", "10 land_air_wing_size=20"] {
            let d = data(&format!("fighter={{type=fighter need={{plane=1}} land_air_wing_size={value}}}"));
            assert!(d.capacity(&e, "plane", &types, AirWingBase::Land).is_err(), "{value}");
        }
        for source in [
            "a={type=fighter need={plane=1} land_air_wing_size=10} b={type=fighter need={plane=1} land_air_wing_size=10}",
            "a={type=fighter need={plane=1} land_air_wing_size=10} a={type=fighter need={plane=1} land_air_wing_size=10}",
        ] {
            assert!(data(source).capacity(&e, "plane", &types, AirWingBase::Land).is_err());
        }
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native unit/equipment definitions")]
    fn native_air_unit_sizes_match_actual_archetypes_and_primary_roles() {
        let dir = crate::testkit::game_dir().expect("native source required");
        let units = crate::units_data::load(&dir.join("common/units"));
        let equipment = crate::equipment::load(&dir.join("common/units/equipment")).unwrap();
        let ordinary = units.air_wings.spec(&equipment, "small_plane_airframe_1", &["fighter".into()], AirWingBase::Land).unwrap().unwrap();
        let carrier =
            units.air_wings.spec(&equipment, "cv_small_plane_airframe_1", &["fighter".into()], AirWingBase::Land).unwrap().unwrap();
        assert_eq!(ordinary.size, 100);
        assert_eq!(carrier.size, 100);
        assert_eq!(ordinary.unit, "fighter");
        assert_eq!(carrier.unit, "cv_fighter");
        assert_ne!(ordinary, carrier);
        for (model, role, base, n) in [
            ("small_plane_airframe_1", "fighter", AirWingBase::Land, 100),
            ("cv_small_plane_airframe_1", "fighter", AirWingBase::Carrier, 10),
            ("cv_small_plane_airframe_1", "fighter", AirWingBase::SubmarineCarrier, 3),
            ("cv_small_plane_airframe_1", "fighter", AirWingBase::MegaCarrier, 10),
            ("medium_plane_scout_plane_airframe_1", "scout_plane", AirWingBase::Land, 10),
            ("large_plane_maritime_patrol_plane_airframe_1", "maritime_patrol_plane", AirWingBase::Land, 10),
            ("large_plane_airframe_1", "strategic_bomber", AirWingBase::MegaCarrier, 5),
            ("transport_plane_equipment_1", "air_transport", AirWingBase::Land, 100),
        ] {
            assert_eq!(units.air_wings.capacity(&equipment, model, &[role.into()], base), Ok(Some(n)), "{model}/{role}/{base:?}");
        }
    }
}
