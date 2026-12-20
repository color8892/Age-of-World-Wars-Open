use super::*;

fn mock_name_of(scope: &str) -> Option<String> {
    match scope {
        "ROOT" => Some("Germany".to_string()),
        "FROM" => Some("France".to_string()),
        "THIS" => Some("Italy".to_string()),
        "PREV" => Some("United Kingdom".to_string()),
        "GER" => Some("German Reich".to_string()),
        "SOV" => Some("Soviet Union".to_string()),
        "alliance_applicant" => Some("Poland".to_string()),
        _ => None,
    }
}

#[test]
fn test_from_root_replacement() {
    let input = "[FROM.GetNameDefCap] seeks our support against [ROOT.GetName]";
    let result = fill(input, &mock_name_of);
    assert_eq!(result, "France seeks our support against Germany");
}

#[test]
fn test_tag_scope_ger() {
    let input = "[GER.GetNameDef] seizes the Bosporus";
    let result = fill(input, &mock_name_of);
    assert_eq!(result, "German Reich seizes the Bosporus");
}

#[test]
fn test_case_insensitive_scope_and_function() {
    let input = "[From.GetNameDefCap] and [root.getname]";
    let result = fill(input, &mock_name_of);
    assert_eq!(result, "France and Germany");
}

#[test]
fn test_unknown_function_removed() {
    let input = "[Root.GetLeader] meets [From.GetFactionName] on [GetAutobahnName]";
    let result = fill(input, &mock_name_of);
    assert_eq!(result, "meets  on");
}

#[test]
fn test_unknown_scope_returning_none_removed() {
    let input = "[UNKNOWN.GetName] declares war on [ROOT.GetName]";
    let result = fill(input, &mock_name_of);
    assert_eq!(result, "declares war on Germany");
}

#[test]
fn test_chinese_text_around_placeholders() {
    let input = "德意志国 [GER.GetNameDef] 占领了博斯普鲁斯海峡";
    let result = fill(input, &mock_name_of);
    assert_eq!(result, "德意志国 German Reich 占领了博斯普鲁斯海峡");
}

#[test]
fn test_unmatched_open_bracket() {
    let input = "Unmatched [ bracket and [FROM.GetName] here [unclosed";
    let result = fill(input, &mock_name_of);
    assert_eq!(result, "Unmatched [ bracket and France here [unclosed");

    let input_just_bracket = "[";
    assert_eq!(fill(input_just_bracket, &mock_name_of), "[");
}

#[test]
fn test_all_recognised_name_functions() {
    let funcs = [
        "GetName",
        "GetNameDef",
        "GetNameDefCap",
        "GetNameWithFlag",
        "GetAdjective",
        "GetAdjectiveCap",
        "GetNonIdeologyName",
        "GetNonIdeologyNameDefCap",
        "GetNonIdeologyNameDef",
    ];
    for func in funcs {
        let input = format!("[ROOT.{func}]");
        assert_eq!(fill(&input, &mock_name_of), "Germany");
    }
}

#[test]
fn test_trim_whitespace() {
    let input = "   [ROOT.GetName]   ";
    assert_eq!(fill(input, &mock_name_of), "Germany");

    let input_empty = "   [UNKNOWN.GetName]   ";
    assert_eq!(fill(input_empty, &mock_name_of), "");
}
