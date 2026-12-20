//! Localized receipts for land-force and war-goal actions in the shared GUI notice.
use crate::assets::loc::Loc;
use serde_json::Value;

pub(super) fn describe(action: &Value, loc: &Loc) -> Option<String> {
    let chinese = loc.language.contains("chinese");
    let (zh, en, field) = match action["kind"].as_str()? {
        "construction_catalog_cancel" => ("取消建造工程", "Cancel construction project", "index"),
        "construction_catalog_move" => ("移動建造工程", "Move construction project", "index"),
        "construction_build" => ("建造建築", "Construct building", "building"),
        "mio_assign" if action["organization"].is_null() => ("移除產線製造商", "Remove production-line manufacturer", "line_id"),
        "mio_assign" => ("指定產線製造商", "Assign production-line manufacturer", "organization"),
        "mio_unlock_trait" => ("解鎖軍工組織特質", "Unlock organization trait", "trait_token"),
        "mio_policy" => ("調整軍工組織政策", "Change organization policy", "organization"),
        "supply_hub_motorization" => ("調整補給樞紐機動化", "Change supply hub motorization", "province"),
        "spymaster_set" => ("任命間諜主管", "Appoint spymaster", "country"),
        "agency_emblem_set" => ("更換機構徽章", "Change agency emblem", "picture"),
        "plan_sharing_set" => ("調整本國計畫分享", "Change own plan sharing", "enabled"),
        "allied_plans_visible" => ("切換盟軍計畫顯示", "Toggle allied plan display", "enabled"),
        "agency_create" => ("建立情報局", "Create intelligence agency", ""),
        "agency_upgrade" => ("升級情報局", "Upgrade intelligence agency", "upgrade"),
        "agency_cancel_creation" => ("取消建立情報局", "Stop founding the intelligence agency", ""),
        "agency_cancel_upgrade" => ("取消情報局升級", "Stop upgrading the intelligence agency", ""),
        "operative_recruit" => ("招募特工", "Recruit operative", "slot"),
        "operative_hire" => ("招募候選特工", "Hire operative candidate", "candidate"),
        "operative_retire" => ("退役特工", "Retire operative", "slot"),
        "intel_operation_prepare" => ("準備情報行動", "Prepare intelligence operation", "operation"),
        "intel_operation_cancel" => ("取消情報行動", "Cancel intelligence operation", "operation"),
        "operative_mission_assign" => ("派遣特工任務", "Assign operative mission", "mission"),
        "operative_mission_recall" => ("召回特工任務", "Recall operative mission", "slot"),
        "cipher" => ("密碼行動", "Cipher action", "target"),
        "advisor_set" => ("任命顧問", "Appoint advisor", "character"),
        "navy_build" => ("建造艦艇", "Build ship", "name"),
        "navy_refit" => ("改裝艦艇", "Refit ship", "ship"),
        "navy_work_pause" => ("暫停/恢復海軍工程", "Pause/resume naval work", "id"),
        "navy_work_cancel" => ("取消海軍工程", "Cancel naval work", "id"),
        "navy_repair_limit" => ("維修船塢上限", "Repair dockyard limit", "limit"),
        "fleet_aggression" => ("調整艦隊交戰積極度", "Change fleet engagement level", "fleet_id"),
        "navy_repair_pause" => ("暫停/恢復艦艇維修", "Pause/resume ship repair", "ship"),
        "army_create" => ("建立軍團", "Create army", "name"),
        "army_rename" => ("重新命名軍團", "Rename army", "name"),
        "army_delete" => ("解散軍團", "Delete army", "army_id"),
        "army_assign" => ("編入軍團", "Assign divisions to army", "army_id"),
        "army_unassign" => ("將選中部隊移出軍團", "Remove selected divisions from their armies", ""),
        "army_general" => ("調整軍團指揮官", "Change army commander", "army_id"),
        "army_exercise" if action["exercising"] == true => ("開始軍團演習", "Start army exercise", "army_id"),
        "army_exercise" => ("停止軍團演習", "Stop army exercise", "army_id"),
        "divisions_move" => ("向省份移動", "Move divisions to province", "target"),
        "divisions_front" => ("部署至前線", "Assign divisions to front", "enemy"),
        "divisions_release" => ("將選中部隊交還自動指揮", "Release selected divisions to automatic control", ""),
        "diplomacy_justify" => ("正当化战争目标", "Justify war goal against", "target"),
        "diplomacy_cancel_justification" => ("取消戰爭目標正當化", "Cancel war goal justification", ""),
        "diplomacy_declare_war" => ("宣戰", "Declare war on", "target"),
        "peace_demand" => ("提交和平要求", "Queue peace demand", "state"),
        "peace_withdraw" => ("撤回和平要求", "Withdraw peace demand", "state"),
        "peace_submit" => ("提交本輪要求", "Submit peace turn", "defeated"),
        "peace_skip" => ("跳過本輪", "Skip peace turn", "defeated"),
        "peace_done" => ("結束和平會議", "Finish peace conference", "defeated"),
        _ => return None,
    };
    let verb = if chinese { zh } else { en };
    if field.is_empty() {
        return Some(verb.into());
    }
    let value = action[field]
        .as_str()
        .map(|s| if matches!(field, "enemy" | "target") { loc.resolve(s) } else { s.into() })
        .unwrap_or_else(|| action[field].to_string());
    Some(format!("{verb}: {value}"))
}

#[cfg(test)]
#[path = "action_text_unit_tests.rs"]
mod tests;
