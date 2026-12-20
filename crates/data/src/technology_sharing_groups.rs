//! Pure simulation-facing technology-sharing catalog projection.

/// One group as the simulation uses it.
#[derive(Clone, Debug, Default)]
pub struct TechSharingGroup {
    pub id: String,
    /// `research_sharing_per_country_bonus`; `None` when the data gives an expression the engine
    /// does not evaluate. Such a group shares nothing rather than a guessed amount.
    pub bonus: Option<f64>,
    /// Technology categories (or folders) the group shares; empty shares every technology.
    pub categories: Vec<String>,
    /// `available`, checked for the receiving country when it starts a research.
    pub available: Option<crate::pdx::Script>,
}

/// Every group, ordered by id.
#[derive(Clone, Debug, Default)]
pub struct TechSharingData {
    pub groups: Vec<TechSharingGroup>,
}

impl TechSharingData {
    pub fn from_catalog(catalog: &crate::technology_sharing::SharingCatalog) -> Self {
        use crate::technology_sharing::PerCountryBonus;
        TechSharingData {
            // The catalog is a BTreeMap by id, so the groups come out sorted for `get`.
            groups: catalog
                .groups
                .values()
                .map(|g| TechSharingGroup {
                    id: g.id.clone(),
                    bonus: match g.per_country_bonus {
                        PerCountryBonus::Literal(v) => Some(v),
                        PerCountryBonus::Unresolved(_) => None,
                    },
                    categories: g.categories.clone(),
                    available: g.available.as_ref().map(|a| a.to_script()),
                })
                .collect(),
        }
    }

    pub fn get(&self, id: &str) -> Option<&TechSharingGroup> {
        self.groups.binary_search_by(|g| g.id.as_str().cmp(id)).ok().and_then(|i| self.groups.get(i))
    }
}
