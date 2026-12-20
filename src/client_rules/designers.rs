use aoww_query::view::designers::AirDraft;

use aoww_core::sim::{CommandError, CountryId, World, aircraft_designs};
use aoww_query::model::designers as model;
pub use aoww_query::query::designers::DivisionSnapshotQueries;
pub use model::*;
#[derive(Clone, Copy)]
pub struct RuntimeRules;
impl model::DesignerRules for RuntimeRules {
    fn economy() -> &'static dyn model::EconomyHost {
        aoww_core::sim::economy_rules()
    }
    fn naval_air() -> &'static dyn model::NavalAirHost {
        aoww_core::sim::naval_air_rules()
    }
    fn trigger(w: &World, script: &model::Script, owner: u16) -> Option<bool> {
        aoww_core::script::conditions::trigger(w, script, owner)
    }
    fn cosmetic_tag(w: &World, owner: CountryId) -> Option<&str> {
        aoww_core::sim::cosmetic_tags::cosmetic_tag(w, owner)
    }
    fn reason(error: model::EconomyCommandError) -> String {
        CommandError::from(error).to_string()
    }
    fn mio_line_panel(
        w: &World,
        owner: u16,
        selected: Option<&str>,
        line: Option<u32>,
    ) -> aoww_query::view::economy_ui::MioManagementPanel {
        crate::query::economy_ui::mio_line_panel(&super::RULES, w, owner, selected, line)
    }
    fn air_preview(
        w: &World,
        owner: CountryId,
        draft: &AirDraft,
        mio: Option<u32>,
    ) -> Result<aoww_core::aircraft_design_validation::SubmissionPreview, String> {
        match draft.parent {
            Some(parent) => aircraft_designs::preview_derived_aircraft_design(w, owner, parent, &draft.modules, mio),
            None => aircraft_designs::aircraft_preview_with_mio(w, owner, &draft.airframe, &draft.modules, mio),
        }
        .map_err(String::from)
    }
}
pub type DesignerQueries<'a> = model::DesignerQueries<'a, RuntimeRules>;
pub type DivisionDesignerQueries<'a> = model::DivisionDesignerQueries<'a, RuntimeRules>;
