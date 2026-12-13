use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SandboxSelectOption {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SandboxParamMeta {
    pub title: String,
    pub section: String,
    pub raw_key: String,
    pub description: String,
    /// `"boolean" | "select" | "number" | "text"`
    pub field_type: String,
    pub options: Vec<SandboxSelectOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SandboxField {
    pub key: String,
    pub raw_key: String,
    pub label: String,
    pub section: String,
    /// `"boolean" | "select" | "number" | "text"`
    pub field_type: String,
    pub value: String,
    pub description: String,
    pub options: Vec<SandboxSelectOption>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct SandboxConfigData {
    pub file_path: String,
    pub exists: bool,
    pub highlighted_fields: Vec<SandboxField>,
    pub all_values: BTreeMap<String, String>,
    pub all_meta: BTreeMap<String, SandboxParamMeta>,
}

fn clean_pz_tags(raw: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in raw.chars() {
        if ch == '<' {
            in_tag = true;
            continue;
        }
        if ch == '>' {
            in_tag = false;
            continue;
        }
        if !in_tag {
            out.push(ch);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_lua_value(raw_val: &str) -> (String, &'static str) {
    let v = raw_val.trim();
    if v.starts_with('"') && v.ends_with('"') && v.len() >= 2 {
        let inner = &v[1..v.len() - 1];
        let unescaped = inner.replace("\\\"", "\"").replace("\\\\", "\\");
        return (unescaped, "text");
    }
    if v == "true" || v == "false" {
        return (v.to_string(), "boolean");
    }
    if v.parse::<f64>().is_ok() {
        return (v.to_string(), "number");
    }
    (v.to_string(), "text")
}

fn parse_option_comment(comment: &str) -> Option<SandboxSelectOption> {
    let (left, right) = comment.split_once('=')?;
    let val = left.trim();
    let label = right.trim();
    if val.is_empty() || label.is_empty() || !val.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(SandboxSelectOption {
        value: val.to_string(),
        label: label.to_string(),
    })
}

fn split_kv_assignment(trimmed: &str) -> Option<(&str, &str)> {
    // Lua comment lines never enter here; match `<ident> = <val>,`
    let (lhs, rhs) = trimmed.split_once('=')?;
    let key = lhs.trim();
    if key.is_empty()
        || !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return None;
    }
    let rhs_no_comma = rhs.trim().trim_end_matches(',').trim();
    Some((key, rhs_no_comma))
}

fn section_label(stack: &[String]) -> String {
    if stack.len() <= 1 {
        "World & Sandbox".to_string()
    } else {
        stack[1..].join(".")
    }
}

fn qualified_key(stack: &[String], key: &str) -> String {
    if stack.len() <= 1 {
        key.to_string()
    } else {
        format!("{}.{}", stack[1..].join("."), key)
    }
}

pub fn parse_pz_sandbox_vars(
    content: &str,
    humanize: fn(&str) -> String,
) -> (BTreeMap<String, String>, BTreeMap<String, SandboxParamMeta>) {
    let mut values = BTreeMap::new();
    let mut meta = BTreeMap::new();
    let mut stack: Vec<String> = Vec::new();
    let mut desc_lines: Vec<String> = Vec::new();
    let mut options: Vec<SandboxSelectOption> = Vec::new();

    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            desc_lines.clear();
            options.clear();
            continue;
        }
        if let Some(comment) = trimmed.strip_prefix("--") {
            let clean = clean_pz_tags(comment.trim());
            if !clean.is_empty() {
                if let Some(opt) = parse_option_comment(&clean) {
                    options.push(opt);
                } else {
                    desc_lines.push(clean);
                }
            }
            continue;
        }

        if let Some((lhs, rhs)) = trimmed.split_once('=') {
            let key = lhs.trim();
            let rhs_trim = rhs.trim();
            if rhs_trim.starts_with('{') {
                if !key.is_empty() {
                    stack.push(key.to_string());
                }
                desc_lines.clear();
                options.clear();
                continue;
            }
        }

        if trimmed == "}" || trimmed == "}," {
            stack.pop();
            desc_lines.clear();
            options.clear();
            continue;
        }

        if stack.is_empty() {
            continue;
        }

        if let Some((key, rhs_val)) = split_kv_assignment(trimmed) {
            if key == "VERSION" && stack.len() == 1 {
                desc_lines.clear();
                options.clear();
                continue;
            }
            let (parsed_val, base_type) = parse_lua_value(rhs_val);
            let qkey = qualified_key(&stack, key);
            let field_type = if options.len() >= 2 && base_type == "number" {
                "select"
            } else {
                base_type
            };

            let title = humanize(key);
            let description = desc_lines.join(" ");
            values.insert(qkey.clone(), parsed_val);
            meta.insert(
                qkey,
                SandboxParamMeta {
                    title,
                    section: section_label(&stack),
                    raw_key: key.to_string(),
                    description,
                    field_type: field_type.to_string(),
                    options: std::mem::take(&mut options),
                },
            );
            desc_lines.clear();
        } else {
            desc_lines.clear();
            options.clear();
        }
    }

    (values, meta)
}

/// Applies value updates to `*_SandboxVars.lua` while preserving exact comments,
/// table hierarchy, indentation, and formatting.
pub fn update_pz_sandbox_vars(content: &str, updates: &BTreeMap<String, String>) -> String {
    if updates.is_empty() || content.trim().is_empty() {
        return content.to_string();
    }
    let uses_crlf = content.contains("\r\n");
    let eol = if uses_crlf { "\r\n" } else { "\n" };
    let mut stack: Vec<String> = Vec::new();
    let mut out_lines: Vec<String> = Vec::new();

    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with("--") || trimmed.is_empty() {
            out_lines.push(raw_line.to_string());
            continue;
        }
        if let Some((lhs, rhs)) = trimmed.split_once('=')
            && rhs.trim().starts_with('{')
        {
            let key = lhs.trim();
            if !key.is_empty() {
                stack.push(key.to_string());
            }
            out_lines.push(raw_line.to_string());
            continue;
        }
        if trimmed == "}" || trimmed == "}," {
            stack.pop();
            out_lines.push(raw_line.to_string());
            continue;
        }
        if !stack.is_empty()
            && let Some((key, rhs_val)) = split_kv_assignment(trimmed)
        {
            let qkey = qualified_key(&stack, key);
            if let Some(new_val) = updates.get(&qkey) {
                let (cur_parsed, base_type) = parse_lua_value(rhs_val);
                let clean_new = new_val.replace(['\r', '\n'], "");
                if clean_new != cur_parsed {
                    let indent_len = raw_line.len() - raw_line.trim_start().len();
                    let indent = &raw_line[..indent_len];
                    let has_comma = trimmed.ends_with(',');
                    let suffix = if has_comma { "," } else { "" };

                    let formatted_val = match base_type {
                        "boolean" => {
                            if clean_new.eq_ignore_ascii_case("true") || clean_new == "1" {
                                Some("true".to_string())
                            } else {
                                Some("false".to_string())
                            }
                        }
                        "number" => {
                            let t = clean_new.trim();
                            t.parse::<f64>().ok().map(|_| t.to_string())
                        }
                        _ => {
                            let escaped = clean_new.replace('\\', "\\\\").replace('"', "\\\"");
                            Some(format!("\"{escaped}\""))
                        }
                    };

                    if let Some(val_str) = formatted_val {
                        out_lines.push(format!("{indent}{key} = {val_str}{suffix}"));
                        continue;
                    }
                }
            }
        }
        out_lines.push(raw_line.to_string());
    }

    let mut out = out_lines.join(eol);
    if content.ends_with('\n') {
        out.push_str(eol);
    }
    out
}

const HIGHLIGHTED_SANDBOX_KEYS: &[(&str, &str, &str)] = &[
    (
        "Zombies",
        "Zombie Population Preset",
        "Overall zombie population preset. Also adjust Population Multiplier below if fine-tuning exact counts.",
    ),
    (
        "Distribution",
        "Zombie Distribution",
        "How zombies spread across the map (Urban Focused vs Uniform).",
    ),
    (
        "ZombieRespawn",
        "Zombie Respawn Preset",
        "Preset frequency for adding new zombies into the world.",
    ),
    (
        "ZombieMigrate",
        "Zombie Migration",
        "Allow zombies to wander into empty chunks inside a cell.",
    ),
    (
        "ZombieConfig.PopulationMultiplier",
        "Population Multiplier",
        "Exact desired zombie count multiplier (Insane=2.5, Very High=1.6, High=1.2, Normal=0.65, Low=0.15, None=0.0).",
    ),
    (
        "ZombieConfig.PopulationStartMultiplier",
        "Starting Population Multiplier",
        "Multiplier applied to desired zombie population on Day 1.",
    ),
    (
        "ZombieConfig.PopulationPeakMultiplier",
        "Peak Population Multiplier",
        "Multiplier reached on the peak population day.",
    ),
    (
        "ZombieConfig.PopulationPeakDay",
        "Population Peak Day",
        "In-game day number when zombie population reaches its peak (1-365).",
    ),
    (
        "ZombieConfig.RespawnHours",
        "Respawn Hours (0 = Disabled)",
        "In-game hours between zombie respawns in a cell. Set to 0 to disable respawning completely.",
    ),
    (
        "ZombieConfig.RespawnUnseenHours",
        "Respawn Unseen Hours",
        "In-game hours a chunk must remain unseen by players before zombies may respawn there.",
    ),
    (
        "ZombieConfig.RespawnMultiplier",
        "Respawn Multiplier",
        "Fraction (0.00-1.00) of a cell's target population respawned every Respawn Hours cycle.",
    ),
    (
        "ZombieConfig.RedistributeHours",
        "Redistribute / Migration Hours",
        "In-game hours before zombies migrate to empty parts of the same cell (0 = disabled).",
    ),
    (
        "ZombieConfig.ZombiesCountBeforeDelete",
        "Max Tracked Zombies Before Cleanup",
        "Cap before excess off-screen zombies are pruned (300 recommended; 0 disables cleanup).",
    ),
    (
        "ZombieLore.Speed",
        "Zombie Speed",
        "Movement speed of zombies (Sprinters, Fast Shamblers, Shamblers, or Random).",
    ),
    (
        "ZombieLore.SprinterPercentage",
        "Sprinter Percentage (%)",
        "Percentage of zombies that are Sprinters when Zombie Speed is Random (0-100).",
    ),
    (
        "ZombieLore.Strength",
        "Zombie Strength",
        "Damage zombies inflict per attack.",
    ),
    (
        "ZombieLore.Toughness",
        "Zombie Toughness",
        "How difficult it is to kill a zombie.",
    ),
    (
        "ZombieLore.Transmission",
        "Knox Virus Transmission",
        "How the zombie infection spreads to players.",
    ),
];

pub fn build_pz_sandbox_data(
    rel_path: String,
    exists: bool,
    raw: &str,
    humanize: fn(&str) -> String,
) -> SandboxConfigData {
    let (all_values, all_meta) = parse_pz_sandbox_vars(raw, humanize);
    let mut highlighted_fields = Vec::new();
    for &(key, label, default_desc) in HIGHLIGHTED_SANDBOX_KEYS {
        if let Some(val) = all_values.get(key) {
            let meta = all_meta.get(key);
            let raw_key = key.rsplit('.').next().unwrap_or(key).to_string();
            let desc = meta
                .map(|m| m.description.as_str())
                .filter(|d| !d.is_empty())
                .unwrap_or(default_desc)
                .to_string();
            highlighted_fields.push(SandboxField {
                key: key.to_string(),
                raw_key,
                label: label.to_string(),
                section: meta.map(|m| m.section.clone()).unwrap_or_default(),
                field_type: meta
                    .map(|m| m.field_type.clone())
                    .unwrap_or_else(|| "number".to_string()),
                value: val.clone(),
                description: desc,
                options: meta.map(|m| m.options.clone()).unwrap_or_default(),
            });
        }
    }

    SandboxConfigData {
        file_path: rel_path,
        exists,
        highlighted_fields,
        all_values,
        all_meta,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_updates_pz_sandbox_vars_cleanly() {
        let sample = concat!(
            "SandboxVars = {\r\n",
            "    VERSION = 6,\r\n",
            "    -- Changing this also sets the \"Population Multiplier\". Default = Normal\r\n",
            "    -- 1 = Insane\r\n",
            "    -- 2 = Very High\r\n",
            "    -- 4 = Normal\r\n",
            "    Zombies = 4,\r\n",
            "    -- Zombie allowed to migrate.\r\n",
            "    ZombieMigrate = true,\r\n",
            "    LootItemRemovalList = \"Base.Hat\",\r\n",
            "    ZombieConfig = {\r\n",
            "        -- The number of hours before zombies respawn.\r\n",
            "        RespawnHours = 0.0,\r\n",
            "        RespawnMultiplier = 0.0,\r\n",
            "    },\r\n",
            "}\r\n",
        );

        let (vals, meta) = parse_pz_sandbox_vars(sample, |k| k.to_string());
        assert_eq!(vals.get("Zombies").map(String::as_str), Some("4"));
        assert_eq!(vals.get("ZombieMigrate").map(String::as_str), Some("true"));
        assert_eq!(vals.get("LootItemRemovalList").map(String::as_str), Some("Base.Hat"));
        assert_eq!(vals.get("ZombieConfig.RespawnHours").map(String::as_str), Some("0.0"));
        assert!(!vals.contains_key("VERSION"));
        assert_eq!(meta["Zombies"].field_type, "select");
        assert_eq!(meta["Zombies"].options.len(), 3);
        assert_eq!(meta["ZombieConfig.RespawnHours"].section, "ZombieConfig");

        let mut updates = BTreeMap::new();
        updates.insert("Zombies".into(), "2".into());
        updates.insert("ZombieMigrate".into(), "false".into());
        updates.insert("ZombieConfig.RespawnHours".into(), "72.0".into());
        updates.insert("ZombieConfig.RespawnMultiplier".into(), "0.15".into());
        updates.insert("LootItemRemovalList".into(), "Base.Hat, Base.Watch".into());

        let updated = update_pz_sandbox_vars(sample, &updates);
        assert!(updated.contains("    Zombies = 2,\r\n"));
        assert!(updated.contains("    ZombieMigrate = false,\r\n"));
        assert!(updated.contains("        RespawnHours = 72.0,\r\n"));
        assert!(updated.contains("        RespawnMultiplier = 0.15,\r\n"));
        assert!(updated.contains("    LootItemRemovalList = \"Base.Hat, Base.Watch\",\r\n"));
        assert!(updated.contains("VERSION = 6,\r\n"));
    }
}
