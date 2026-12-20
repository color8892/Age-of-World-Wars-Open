use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct DirectStateModifiers(pub BTreeMap<String, f64>);
