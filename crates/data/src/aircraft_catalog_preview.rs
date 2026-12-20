use super::*;
use std::collections::{BTreeMap, BTreeSet};

// ---------------------------------------------------------------------------
// C: pure stat preview
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum PreviewError {
    UnknownAirframe(String),
    UnresolvedAirframe {
        id: String,
        reason: String,
    },
    UnresolvedModule {
        id: String,
        reason: String,
    },
    InvalidFit(Vec<FitError>),
    /// 資料含非有限值（inf／NaN）或計算溢出；附欄位與來源。
    NonFiniteValue {
        key: String,
        value: String,
        source: String,
    },
}

impl std::fmt::Display for PreviewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PreviewError::UnknownAirframe(id) => write!(f, "未知機身 {id}"),
            PreviewError::UnresolvedAirframe { id, reason } => {
                write!(f, "機身 {id} 無法解析: {reason}")
            }
            PreviewError::UnresolvedModule { id, reason } => {
                write!(f, "模組 {id} 無法解析: {reason}")
            }
            PreviewError::InvalidFit(errors) => {
                write!(f, "配置無效: ")?;
                for (i, e) in errors.iter().enumerate() {
                    if i > 0 {
                        write!(f, "; ")?;
                    }
                    write!(f, "{e}")?;
                }
                Ok(())
            }
            PreviewError::NonFiniteValue { key, value, source } => {
                write!(f, "欄位 {key} 的值 {value} 非有限（來源 {source}）")
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RawStat {
    /// 機身基數；缺欄位為 None（引擎規則視為 0），與顯式 0 不同。
    pub base: Option<f64>,
    pub add: f64,
    pub multiply: f64,
}

#[derive(Debug, Clone, Default)]
pub struct StatPreview {
    pub airframe: String,
    /// (slot, module)，含沿用的 default，依 slot 排序。
    pub fitted: Vec<(String, String)>,
    /// 已套用公式的鍵（不含 thrust／weight 等 incomplete 項）。
    pub totals: BTreeMap<String, f64>,
    /// 各鍵的 base／add／multiply 合成值。
    pub raw: BTreeMap<String, RawStat>,
    /// build_cost_ic 的合成值；None 表示資料缺（不是免費）。
    pub production_cost_ic: Option<f64>,
    /// 本預覽未涵蓋的遊戲機制（固定清單＋資料觸發的項目）。
    pub incomplete_features: Vec<String>,
    pub diagnostics: Vec<String>,
    /// 科技／DLC／國家限制未評估——本模組恆為 true。
    pub gates_not_evaluated: bool,
}

impl AircraftCatalog {
    /// 純數值預覽：不讀 World、不花 XP、不改庫存。先做 `validate_fit`，
    /// 無效配置直接回傳錯誤；未提供的槽位沿用已確認的 default；同一模組
    /// 裝兩個槽位就計兩次。乘法修正可為負，不做 clamp。
    pub fn preview(&self, airframe_id: &str, slots: &BTreeMap<String, String>) -> Result<StatPreview, PreviewError> {
        let resolved = match self.resolve_airframe(airframe_id) {
            Ok(r) => r,
            Err(ResolveError::Unknown { id }) => return Err(PreviewError::UnknownAirframe(id)),
            Err(e) => return Err(PreviewError::UnresolvedAirframe { id: airframe_id.to_string(), reason: e.reason() }),
        };
        let check = self.validate_fit(airframe_id, slots);
        if !check.ok {
            if !check.unresolved.is_empty() {
                return Err(PreviewError::UnresolvedAirframe { id: airframe_id.to_string(), reason: check.unresolved.join("; ") });
            }
            return Err(PreviewError::InvalidFit(check.errors));
        }

        // 最終配置：default 為底、顯式輸入覆蓋（empty 代表清空該槽）。
        let mut fit: BTreeMap<String, String> = match &resolved.default_modules {
            DefaultsSpec::Block(m) => m
                .iter()
                .filter(|(_, module)| module.as_str() != EMPTY_MODULE)
                .map(|(slot, module)| (slot.clone(), module.clone()))
                .collect(),
            DefaultsSpec::Missing => BTreeMap::new(),
        };
        for (slot, module) in slots {
            if module == EMPTY_MODULE {
                fit.remove(slot);
            } else {
                fit.insert(slot.clone(), module.clone());
            }
        }

        let mut preview = StatPreview {
            airframe: airframe_id.to_string(),
            fitted: fit.into_iter().collect(),
            gates_not_evaluated: true,
            incomplete_features: [
                "thrust（引擎推力對速度／重量的影響無公式依據）",
                "weight（重量系統無公式依據，不編造速度懲罰）",
                "mission_type_stats（任務限定修正未套用）",
                "slot_scoped_modifiers（限定槽位修正未套用）",
                "module_role_changes（add_equipment_type／任務角色改變未套用）",
                "dismantle_costs（dismantle_cost_* 未計算）",
                "module_count_limits（module_count_limit 未強制）",
                "conversion_costs（can_convert_from 未計算）",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            ..Default::default()
        };

        // 收集鍵：機身基數 ∪ 各模組 add/multiply。
        let mut keys: BTreeSet<String> = resolved.stats.keys().cloned().collect();
        let mut module_resolved: Vec<(String, ResolvedModule)> = Vec::new();
        for (slot, module) in &preview.fitted {
            let m = self.resolve_module(module).map_err(|e| PreviewError::UnresolvedModule { id: module.clone(), reason: e.reason() })?;
            keys.extend(m.add_stats.keys().cloned());
            keys.extend(m.multiply_stats.keys().cloned());
            module_resolved.push((slot.clone(), m));
        }

        for key in &keys {
            if UNFORMULA_STATS.contains(&key.as_str()) {
                continue;
            }
            let mut base = None;
            if let Some(text) = resolved.stats.get(key) {
                match parse_stat(text) {
                    Ok(v) => base = Some(v),
                    Err(StatParse::UnresolvedConstant) => {
                        preview.diagnostics.push(format!(
                            "鍵 {key} 的機身基數是未解析常數 {text}（來源 {}），不當 0，從 totals 排除",
                            resolved.stat_sources.get(key).cloned().unwrap_or_default()
                        ));
                        preview.incomplete_features.push(format!("unresolved_constant:{key}"));
                        continue;
                    }
                    Err(StatParse::NonNumeric) => {
                        preview.diagnostics.push(format!("鍵 {key} 的機身基數 {text:?} 是非數值屬性，不計入"));
                        continue;
                    }
                    Err(StatParse::NonFinite) => {
                        return Err(PreviewError::NonFiniteValue {
                            key: key.clone(),
                            value: text.clone(),
                            source: resolved.stat_sources.get(key).cloned().unwrap_or_default(),
                        });
                    }
                }
            }
            let mut add = 0.0;
            let mut multiply = 0.0;
            let mut key_unresolved = false;
            for (slot, m) in &module_resolved {
                for (map, target) in [(&m.add_stats, &mut add), (&m.multiply_stats, &mut multiply)] {
                    if let Some(text) = map.get(key) {
                        match parse_stat(text) {
                            Ok(v) => *target += v,
                            Err(StatParse::UnresolvedConstant) => {
                                preview
                                    .diagnostics
                                    .push(format!("模組 {}（槽位 {slot}）的 {key} 是未解析常數 {text}，不當 0，鍵從 totals 排除", m.id));
                                preview.incomplete_features.push(format!("unresolved_constant:{key}"));
                                key_unresolved = true;
                            }
                            Err(StatParse::NonNumeric) => {
                                preview.diagnostics.push(format!("模組 {} 的 {key} 值 {text:?} 非數值，略過", m.id));
                            }
                            Err(StatParse::NonFinite) => {
                                return Err(PreviewError::NonFiniteValue {
                                    key: key.clone(),
                                    value: text.clone(),
                                    source: m
                                        .add_sources
                                        .get(key)
                                        .or_else(|| m.multiply_sources.get(key))
                                        .cloned()
                                        .unwrap_or_else(|| m.sources.first().cloned().unwrap_or_default()),
                                });
                            }
                        }
                    }
                }
            }
            if key_unresolved {
                continue;
            }
            let b = base.unwrap_or(0.0);
            let total = (b + add) * (1.0 + multiply) * crate::defines::aircraft_stat_factor(key);
            if !total.is_finite() {
                return Err(PreviewError::NonFiniteValue {
                    key: key.clone(),
                    value: "計算結果非有限".into(),
                    source: resolved.stat_sources.get(key).cloned().unwrap_or_default(),
                });
            }
            preview.raw.insert(key.clone(), RawStat { base, add, multiply });
            preview.totals.insert(key.clone(), total);
        }
        preview.production_cost_ic = preview.totals.get("build_cost_ic").copied();
        Ok(preview)
    }
}

enum StatParse {
    NonFinite,
    UnresolvedConstant,
    NonNumeric,
}

fn parse_stat(text: &str) -> Result<f64, StatParse> {
    if text.starts_with('@') {
        return Err(StatParse::UnresolvedConstant);
    }
    match text.parse::<f64>() {
        Ok(v) if v.is_finite() => Ok(v),
        Ok(_) => Err(StatParse::NonFinite),
        Err(_) => Err(StatParse::NonNumeric),
    }
}
