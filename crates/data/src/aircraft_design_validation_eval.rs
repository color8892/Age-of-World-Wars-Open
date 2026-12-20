use super::*;
use crate::aircraft_catalog::{AircraftCatalog, EMPTY_MODULE, ResolveError, ResolvedModule, ResolvedSlots};
use crate::aircraft_design_draft::DraftReadiness;
use aoww_types::cast;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn evaluate_submission(
    catalog: &AircraftCatalog,
    airframe_id: &str,
    overrides: &BTreeMap<String, String>,
    ctx: &dyn GateContext,
) -> SubmissionPreview {
    let mut diagnostics: Vec<Diagnostic> = Vec::new();
    let mut gates: Vec<GateRecord> = Vec::new();
    let mut notes: Vec<String> = Vec::new();

    // -- 結構（catalog.validate_fit 經草稿層同一規則） --------------------
    let resolved = match catalog.resolve_airframe(airframe_id) {
        Ok(r) => Some(r),
        Err(ResolveError::Unknown { id }) => {
            diagnostics.push(Diagnostic::blocker("airframe_unknown", id, "機身不在目錄".to_string()));
            None
        }
        Err(e) => {
            diagnostics.push(Diagnostic::blocker("airframe_unresolved", airframe_id.to_string(), e.to_string()));
            None
        }
    };
    let mut readiness = DraftReadiness::StructurallyInvalid;
    let mut check = crate::aircraft_catalog::FitCheck::default();
    if resolved.is_some() {
        // 以 catalog.validate_fit 直接求值（草稿層 status 的同一來源），
        // 避免為了非草稿輸入建立暫態 AircraftDraft。
        check = catalog.validate_fit(airframe_id, overrides);
        readiness = classify(&check);
    }
    for error in &check.errors {
        diagnostics.push(Diagnostic::blocker("structure_invalid", airframe_id.to_string(), error.to_string()));
    }
    for reason in &check.unresolved {
        diagnostics.push(Diagnostic::blocker("structure_unresolved", airframe_id.to_string(), reason.clone()));
    }
    if let Some(resolved) = &resolved {
        // 無槽位機身（固定型號）不是可設計對象；草稿層建立時已拒絕，這裡
        // 防護 catalog 在草稿建立後被換掉的情境。
        if !matches!(resolved.module_slots, ResolvedSlots::Block(_)) {
            diagnostics.push(Diagnostic::blocker(
                "slots_unavailable",
                airframe_id.to_string(),
                "機身沒有已解析的 module_slots，不是可設計對象",
            ));
        }
        for reason in &resolved.incomplete {
            diagnostics.push(Diagnostic::blocker("airframe_incomplete", airframe_id.to_string(), reason.clone()));
        }
    }
    notes.extend(check.notes.iter().cloned());

    // -- 最終配置：default 為底、顯式覆蓋、empty 清空（catalog.preview 同規則）
    let mut fitted: BTreeMap<String, String> = match &resolved {
        Some(r) => match &r.default_modules {
            crate::aircraft_catalog::DefaultsSpec::Block(m) => m
                .iter()
                .filter(|(_, module)| module.as_str() != EMPTY_MODULE)
                .map(|(slot, module)| (slot.clone(), module.clone()))
                .collect(),
            crate::aircraft_catalog::DefaultsSpec::Missing => BTreeMap::new(),
        },
        None => BTreeMap::new(),
    };
    for (slot, module) in overrides {
        if module == EMPTY_MODULE {
            fitted.remove(slot);
        } else {
            fitted.insert(slot.clone(), module.clone());
        }
    }

    // 模組解析（fitted 全部；解析失敗即 blocker——validate_fit 已涵蓋未知模組，
    // 此處捕捉繼承鏈錯誤）。
    let mut module_resolved: BTreeMap<String, ResolvedModule> = BTreeMap::new();
    let old = ctx.parent_modules();
    for module in
        fitted.values().chain(old.into_iter().flat_map(|m| m.values())).filter(|m| m.as_str() != EMPTY_MODULE).collect::<BTreeSet<_>>()
    {
        match catalog.resolve_module(module) {
            Ok(r) => {
                module_resolved.insert(module.clone(), r);
            }
            Err(e) => diagnostics.push(Diagnostic::blocker("module_unresolved", module.clone(), e.to_string())),
        }
    }

    // -- 門檻 -------------------------------------------------------------
    if let Some(resolved) = &resolved {
        // 檔案層門檻：機身鏈與模組鏈的所有來源檔。
        let mut files: BTreeSet<&str> = resolved.sources.iter().map(String::as_str).collect();
        for m in module_resolved.values() {
            files.extend(m.sources.iter().map(String::as_str));
        }
        let mut seen: BTreeSet<(&str, &str, &str)> = BTreeSet::new();
        for gate in &catalog.file_gates {
            if !files.contains(gate.file.as_str()) {
                continue;
            }
            let key = (gate.file.as_str(), gate.section.as_str(), gate.name.as_str());
            if !seen.insert(key) {
                continue;
            }
            let outcome = gate_outcome(ctx.evaluate_trigger(&gate.script));
            gates.push(GateRecord {
                kind: GateKind::FileGate { file: gate.file.clone(), section: gate.section.clone() },
                subject: gate.file.clone(),
                source: gate.file.clone(),
                outcome,
            });
        }

        // 機身定義層門檻：整條繼承鏈都必須成立（原型別門檻及於變體；
        // 保守聯集只會多拒絕、不會漏放行）。
        for name in &resolved.chain {
            let Some(def) = catalog.airframes.get(name) else { continue };
            for named in &def.gates {
                let outcome = gate_outcome(ctx.evaluate_trigger(&named.script));
                gates.push(GateRecord {
                    kind: GateKind::DefinitionGate { def: def.id.clone(), name: named.name.clone() },
                    subject: def.id.clone(),
                    source: def.source.clone(),
                    outcome,
                });
            }
            for (key, value) in &def.scalar_gates {
                if key == "has_dlc" {
                    let outcome = gate_outcome(ctx.has_dlc(value));
                    gates.push(GateRecord {
                        kind: GateKind::DefinitionDlc { def: def.id.clone() },
                        subject: format!("{def}:{value}", def = def.id, value = value),
                        source: def.source.clone(),
                        outcome,
                    });
                }
            }
            for named in &def.restrictions {
                if named.name == "can_be_produced" {
                    let outcome = gate_outcome(ctx.evaluate_trigger(&named.script));
                    gates.push(GateRecord {
                        kind: GateKind::CanBeProduced { def: def.id.clone() },
                        subject: def.id.clone(),
                        source: def.source.clone(),
                        outcome,
                    });
                }
            }
        }

        // 機身研發解鎖。
        let outcome = gate_outcome(ctx.airframe_tech_unlocked(airframe_id));
        gates.push(GateRecord { kind: GateKind::AirframeTech, subject: airframe_id.to_string(), source: String::new(), outcome });

        // 槽位層門檻（全部已解析槽位；原版飛機資料目前沒有，fixture 覆蓋）。
        if let ResolvedSlots::Block(slot_defs) = &resolved.module_slots {
            // 槽位定義的來源：繼承鏈上第一個含顯式 slot 區塊且含此槽的定義。
            let slot_source = |slot: &str| -> String {
                for name in &resolved.chain {
                    let Some(def) = catalog.airframes.get(name) else { continue };
                    if let crate::aircraft_catalog::SlotsSpec::Block(map) = &def.module_slots
                        && map.contains_key(slot)
                    {
                        return def.source.clone();
                    }
                }
                String::new()
            };
            for (slot, sd) in slot_defs {
                for named in &sd.gates {
                    let outcome = gate_outcome(ctx.evaluate_trigger(&named.script));
                    gates.push(GateRecord {
                        kind: GateKind::SlotGate { slot: slot.clone(), name: named.name.clone() },
                        subject: slot.clone(),
                        source: slot_source(slot),
                        outcome,
                    });
                }
            }
        }

        // 模組層門檻：檔案門檻已在上面按來源檔評估；這裡評估定義層
        // limit／allow、scalar has_dlc 與研發解鎖（每個 fitted 模組）。
        for (slot, module) in &fitted {
            let Some(rm) = module_resolved.get(module) else { continue };
            for name in &rm.chain {
                let Some(def) = catalog.modules.get(name) else { continue };
                for named in &def.gates {
                    let outcome = gate_outcome(ctx.evaluate_trigger(&named.script));
                    gates.push(GateRecord {
                        kind: GateKind::ModuleGate { module: module.clone(), name: named.name.clone() },
                        subject: format!("{module}（槽位 {slot}）"),
                        source: def.source.clone(),
                        outcome,
                    });
                }
                for (key, value) in &def.scalar_gates {
                    if key == "has_dlc" {
                        let outcome = gate_outcome(ctx.has_dlc(value));
                        gates.push(GateRecord {
                            kind: GateKind::ModuleDlc { module: module.clone() },
                            subject: format!("{module}:{value}"),
                            source: def.source.clone(),
                            outcome,
                        });
                    }
                }
            }
            let outcome = gate_outcome(ctx.module_tech_unlocked(module));
            gates.push(GateRecord {
                kind: GateKind::ModuleTech { module: module.clone() },
                subject: format!("{module}（槽位 {slot}）"),
                source: rm.sources.first().cloned().unwrap_or_default(),
                outcome,
            });
        }

        // Failed／Unknown 的門檻轉成 blocker（未知結果不可允許提交）。
        for record in &gates {
            if let Some(diag) = record.diag() {
                diagnostics.push(diag);
            }
        }

        // module_count_limit：對安裝後整份配置檢查（預設與重複都計入）。
        let (count_limits, unparsed) = collect_count_limits(catalog, &resolved.chain);
        for (detail_subject, detail) in unparsed {
            diagnostics.push(Diagnostic::blocker("module_count_limit_unparsed", detail_subject, detail));
        }
        for (target, limit) in &count_limits {
            let Some(max) = limit.max else {
                diagnostics.push(Diagnostic::blocker(
                    "module_count_limit_unparsed",
                    count_subject(target),
                    "上限無法解析，fail-closed".to_string(),
                ));
                continue;
            };
            let count = match target {
                CountTarget::Module(id) => aoww_types::cast::to_u32(fitted.values().filter(|m| *m == id).count()),
                CountTarget::Category(c) => aoww_types::cast::to_u32(
                    fitted
                        .values()
                        .filter(|m| module_resolved.get(*m).and_then(|r| r.category.as_deref()).is_some_and(|mc| mc == c))
                        .count(),
                ),
            };
            if count > max {
                diagnostics.push(Diagnostic::blocker(
                    "module_count_limit",
                    count_subject(target),
                    format!("安裝後 {count} 個，上限 {max}（{target_src}）", target_src = limit.source),
                ));
            }
        }
    }

    // -- 成本 -------------------------------------------------------------
    // 純數值預覽（結構完整才有意義；InvalidFit 的錯誤已在結構診斷逐項保留）。
    let mut stat_preview = None;
    if readiness == DraftReadiness::StructurallyComplete {
        let preview = match ctx.aircraft_semantics_rules() {
            Some((factor, naval)) => catalog
                .semantics(airframe_id, overrides, factor, naval)
                .map(|s| s.base)
                .map_err(|e| crate::aircraft_catalog::PreviewError::UnresolvedAirframe { id: airframe_id.into(), reason: e }),
            None => catalog.preview(airframe_id, overrides),
        };
        match preview {
            Ok(p) => stat_preview = Some(p),
            Err(crate::aircraft_catalog::PreviewError::InvalidFit(errors)) => {
                for error in errors {
                    diagnostics.push(Diagnostic::blocker("structure_invalid", airframe_id.to_string(), error.to_string()));
                }
            }
            Err(e) => diagnostics.push(Diagnostic::blocker("stat_preview_failed", airframe_id.to_string(), e.to_string())),
        }
    }
    let production_cost_ic_hundredths =
        stat_preview.as_ref().and_then(|p| p.production_cost_ic).map(|cost| cast::f64_to_i64((cost * 100.0).round()));
    if readiness == DraftReadiness::StructurallyComplete {
        match production_cost_ic_hundredths {
            Some(cost) if cost > 0 && cost < 10_000_000_000 => {}
            Some(cost) => diagnostics.push(Diagnostic::blocker(
                "invalid_cost",
                airframe_id.to_string(),
                format!("build_cost_ic 合成值 {cost} 超出可接受範圍（沿用引擎 0 < cost < 1 億 IC）"),
            )),
            None => diagnostics.push(Diagnostic::blocker(
                "missing_cost",
                airframe_id.to_string(),
                "機身與模組都沒有 build_cost_ic 資料；缺成本不當作零".to_string(),
            )),
        }
    }

    // XP 費用。
    let (xp_entries, xp_blockers) = xp_entries(&fitted, &module_resolved, ctx);
    diagnostics.extend(xp_blockers);
    let xp_total: Option<i64> = {
        let total = xp_entries.iter().try_fold(0i64, |sum, entry| sum.checked_add(entry.hundredths));
        if total.is_none() {
            diagnostics.push(Diagnostic::blocker("xp_undetermined", airframe_id.to_owned(), "aircraft XP total exceeds integer range"));
        }
        // 任一模組無依據時總費用不可用（xp_entries 不含無依據模組）。
        let all_determined = !diagnostics.iter().any(|d| d.code == "xp_undetermined");
        total.filter(|_| all_determined)
    };
    if xp_total.is_some() {
        match ctx.air_experience_hundredths() {
            Some(balance) if balance < xp_total.unwrap_or(0) => diagnostics.push(Diagnostic::blocker(
                "insufficient_xp",
                airframe_id.to_string(),
                format!("需要 {:.2} 空軍經驗，只有 {:.2}", xp_total.unwrap_or(0) as f64 / 100.0, balance as f64 / 100.0),
            )),
            Some(_) => {}
            None => diagnostics.push(Diagnostic::blocker(
                "xp_balance_unknown",
                airframe_id.to_string(),
                "空軍經驗餘額無法取得；未知結果不可提交".to_string(),
            )),
        }
    }

    // 資源 payload。
    let mut resources: BTreeMap<String, i64> = BTreeMap::new();
    if let Some(resolved) = &resolved {
        match airframe_resources(catalog, &resolved.chain) {
            Ok(base) => {
                for (k, v) in base {
                    resources.insert(k, v);
                }
            }
            Err(reason) => diagnostics.push(Diagnostic::blocker("resources_unparsed", airframe_id.to_string(), reason)),
        }
        for module in fitted.values() {
            let Some(rm) = module_resolved.get(module) else { continue };
            match module_resources(rm, catalog) {
                Ok(costs) => {
                    for (k, v) in costs {
                        *resources.entry(k).or_insert(0) += v;
                    }
                }
                Err(reason) => diagnostics.push(Diagnostic::blocker("resources_unparsed", module.clone(), reason)),
            }
        }
    }

    // Resource-saving modules declare signed deltas (vanilla non-strategic
    // materials: aluminium=-2). Clamp only the completed resource requirement.
    for n in resources.values_mut() {
        *n = (*n).max(0);
    }
    let committable = !diagnostics.iter().any(|d| d.severity == Severity::Blocker);
    SubmissionPreview {
        airframe: airframe_id.to_string(),
        readiness,
        committable,
        gates,
        diagnostics,
        notes,
        stat_preview,
        production_cost_ic_hundredths,
        xp_entries,
        xp_cost_hundredths: xp_total,
        resources,
    }
}

fn gate_outcome(result: Option<bool>) -> GateOutcome {
    match result {
        Some(true) => GateOutcome::Passed,
        Some(false) => GateOutcome::Failed,
        None => GateOutcome::Unknown,
    }
}

fn count_subject(target: &CountTarget) -> String {
    match target {
        CountTarget::Module(id) => format!("模組 {id}"),
        CountTarget::Category(c) => format!("分類 {c}"),
    }
}

/// 以 catalog.validate_fit 的結果重現草稿層 readiness 分類（同一規則；見
/// aircraft_design_draft::classify_readiness）。機身層 incomplete 不改變
/// readiness，由 airframe_incomplete blocker 單獨阻止提交。
fn classify(check: &crate::aircraft_catalog::FitCheck) -> DraftReadiness {
    use crate::aircraft_catalog::FitError;
    let mut unfilled = false;
    for error in &check.errors {
        match error {
            FitError::RequiredSlotNotFilled { .. } | FitError::RequiredSlotExplicitlyEmpty { .. } => {
                unfilled = true;
            }
            _ => return DraftReadiness::StructurallyInvalid,
        }
    }
    if unfilled || !check.unresolved.is_empty() { DraftReadiness::Incomplete } else { DraftReadiness::StructurallyComplete }
}
