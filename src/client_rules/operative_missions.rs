//! Bind mission drafts to the runtime rules, localized country names and dispatcher errors.
use aoww_core::sim::{CommandError, World};
use aoww_query::model::operative_missions::{self, MissionRules};
use aoww_query::view::presentation::CountryAppearance;
pub struct RuntimeRules;
impl MissionRules for RuntimeRules {
    fn host() -> &'static dyn aoww_query::query::operative_missions::IntelHost {
        aoww_core::sim::intel_rules()
    }
    fn appearance(w: &World, owner: u16) -> Option<CountryAppearance> {
        crate::query::presentation::country_appearance(w, owner)
    }
    fn reason(error: aoww_query::query::operative_missions::IntelCommandError) -> String {
        CommandError::from(error).to_string()
    }
}
pub type OperativeMissionQueries<'a> = operative_missions::OperativeMissionQueries<'a, RuntimeRules>;
