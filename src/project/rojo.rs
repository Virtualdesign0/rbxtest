use crate::project::{VirtualNode, confine_existing_path, dom, relative_posix_path};
use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_ROJO_DEPTH: usize = 64;
const MAX_ROJO_FILE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_JSON_TO_LUAU_DEPTH: usize = 64;

#[derive(Debug, Deserialize)]
struct RojoProjectFile {
    name: String,
    tree: Value,
}

#[derive(Debug, Deserialize)]
struct MetaFile {
    #[serde(rename = "className")]
    class_name: Option<String>,
    properties: Option<Map<String, Value>>,
}

#[derive(Debug, Deserialize)]
struct JsonModelNode {
    #[serde(rename = "Name")]
    name: Option<String>,
    #[serde(rename = "ClassName")]
    class_name: String,
    #[serde(rename = "Properties")]
    properties: Option<Map<String, Value>>,
    #[serde(rename = "Children")]
    children: Option<Vec<JsonModelNode>>,
}

fn read_text_no_bom(path: &Path) -> Result<String> {
    let meta = fs::metadata(path)?;
    if meta.len() > MAX_ROJO_FILE_BYTES {
        anyhow::bail!(
            "File exceeds {} byte limit: {}",
            MAX_ROJO_FILE_BYTES,
            path.display()
        );
    }
    let raw = fs::read_to_string(path)?;
    Ok(raw.strip_prefix('\u{FEFF}').unwrap_or(&raw).to_string())
}

pub fn parse_rojo_json_str(
    raw: &str,
    base_dir: &Path,
    workspace_root: &Path,
) -> Result<VirtualNode> {
    let mut visited_dirs = BTreeSet::new();
    let mut visited_projects = BTreeSet::new();
    parse_rojo_json_str_inner(
        raw,
        base_dir,
        workspace_root,
        0,
        &mut visited_dirs,
        &mut visited_projects,
    )
}

fn parse_rojo_json_str_inner(
    raw: &str,
    base_dir: &Path,
    workspace_root: &Path,
    depth: usize,
    visited_dirs: &mut BTreeSet<PathBuf>,
    visited_projects: &mut BTreeSet<PathBuf>,
) -> Result<VirtualNode> {
    if depth > MAX_ROJO_DEPTH {
        anyhow::bail!("Rojo project nesting exceeds maximum depth ({MAX_ROJO_DEPTH})");
    }
    let clean = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);
    let project: RojoProjectFile =
        serde_json::from_str(clean).context("Invalid Rojo project JSON")?;
    parse_tree_node_inner(
        &project.name,
        &project.tree,
        base_dir,
        workspace_root,
        depth,
        visited_dirs,
        visited_projects,
    )
}

pub fn load_rojo_project(project_path: &Path, workspace_root: &Path) -> Result<VirtualNode> {
    let mut visited_dirs = BTreeSet::new();
    let mut visited_projects = BTreeSet::new();
    load_rojo_project_inner(
        project_path,
        workspace_root,
        0,
        &mut visited_dirs,
        &mut visited_projects,
    )
}

fn load_rojo_project_inner(
    project_path: &Path,
    workspace_root: &Path,
    depth: usize,
    visited_dirs: &mut BTreeSet<PathBuf>,
    visited_projects: &mut BTreeSet<PathBuf>,
) -> Result<VirtualNode> {
    if depth > MAX_ROJO_DEPTH {
        anyhow::bail!("Rojo project nesting exceeds maximum depth ({MAX_ROJO_DEPTH})");
    }
    let confined = confine_existing_path(workspace_root, project_path)?;
    if !visited_projects.insert(confined.clone()) {
        anyhow::bail!(
            "Circular Rojo project reference detected: {}",
            project_path.display()
        );
    }
    let result = (|| {
        let raw = read_text_no_bom(&confined)
            .with_context(|| format!("Could not read {}", confined.display()))?;
        let base_dir = confined.parent().unwrap_or(workspace_root);
        parse_rojo_json_str_inner(
            &raw,
            base_dir,
            workspace_root,
            depth + 1,
            visited_dirs,
            visited_projects,
        )
        .with_context(|| format!("Invalid Rojo project JSON in {}", confined.display()))
    })();
    visited_projects.remove(&confined);
    result
}

fn parse_tree_node_inner(
    name: &str,
    value: &Value,
    base_dir: &Path,
    workspace_root: &Path,
    depth: usize,
    visited_dirs: &mut BTreeSet<PathBuf>,
    visited_projects: &mut BTreeSet<PathBuf>,
) -> Result<VirtualNode> {
    if depth > MAX_ROJO_DEPTH {
        anyhow::bail!("Rojo tree exceeds maximum depth ({MAX_ROJO_DEPTH}) at '{name}'");
    }
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("Rojo tree node '{name}' must be a JSON object"))?;

    let mut node = if let Some(path_entry) = obj.get("$path") {
        if let Some(path_str) = path_entry.as_str() {
            let resolved = base_dir.join(path_str);
            load_filesystem_node_inner(
                name,
                &resolved,
                workspace_root,
                depth + 1,
                visited_dirs,
                visited_projects,
            )?
        } else if let Some(opt_str) = path_entry
            .as_object()
            .and_then(|m| m.get("optional"))
            .and_then(|v| v.as_str())
        {
            let resolved = base_dir.join(opt_str);
            if resolved.exists() || resolved.symlink_metadata().is_ok() {
                load_filesystem_node_inner(
                    name,
                    &resolved,
                    workspace_root,
                    depth + 1,
                    visited_dirs,
                    visited_projects,
                )?
            } else {
                let class_name = obj
                    .get("$className")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Folder");
                VirtualNode::new(name, class_name)
            }
        } else {
            anyhow::bail!("Invalid $path entry on Rojo node '{name}'");
        }
    } else {
        let class_name = obj
            .get("$className")
            .and_then(|v| v.as_str())
            .unwrap_or("Folder");
        VirtualNode::new(name, class_name)
    };

    if let Some(explicit_class) = obj.get("$className").and_then(|v| v.as_str()) {
        node.class_name = explicit_class.to_string();
    }

    if let Some(props) = obj.get("$properties").and_then(|v| v.as_object()) {
        apply_properties(&mut node, props);
    }

    for (key, child_val) in obj {
        if key.starts_with('$') {
            continue;
        }
        let child = parse_tree_node_inner(
            key,
            child_val,
            base_dir,
            workspace_root,
            depth + 1,
            visited_dirs,
            visited_projects,
        )?;
        node.merge_child(child);
    }

    Ok(node)
}

pub fn load_filesystem_node(name: &str, path: &Path, workspace_root: &Path) -> Result<VirtualNode> {
    let mut visited_dirs = BTreeSet::new();
    let mut visited_projects = BTreeSet::new();
    load_filesystem_node_inner(
        name,
        path,
        workspace_root,
        0,
        &mut visited_dirs,
        &mut visited_projects,
    )
}

fn load_filesystem_node_inner(
    name: &str,
    path: &Path,
    workspace_root: &Path,
    depth: usize,
    visited_dirs: &mut BTreeSet<PathBuf>,
    visited_projects: &mut BTreeSet<PathBuf>,
) -> Result<VirtualNode> {
    if depth > MAX_ROJO_DEPTH {
        anyhow::bail!(
            "Rojo directory nesting exceeds maximum depth ({MAX_ROJO_DEPTH}) at {}",
            path.display()
        );
    }
    if !path.exists() && path.symlink_metadata().is_err() {
        anyhow::bail!("Rojo $path does not exist: {}", path.display());
    }
    let canonical = confine_existing_path(workspace_root, path)?;

    if canonical.is_file() {
        return load_file_node(
            name,
            &canonical,
            workspace_root,
            depth,
            visited_dirs,
            visited_projects,
        );
    }

    if !visited_dirs.insert(canonical.clone()) {
        anyhow::bail!(
            "Circular directory or symlink loop detected: {}",
            path.display()
        );
    }

    let result = (|| {
        let mut node = VirtualNode::new(name, "Folder");

        let init_candidates = [
            ("init.server.luau", "Script"),
            ("init.server.lua", "Script"),
            ("init.client.luau", "LocalScript"),
            ("init.client.lua", "LocalScript"),
            ("init.luau", "ModuleScript"),
            ("init.lua", "ModuleScript"),
        ];

        for (file_name, class_name) in init_candidates {
            let candidate = canonical.join(file_name);
            if candidate.is_file() {
                let safe_candidate = confine_existing_path(workspace_root, &candidate)?;
                node.class_name = class_name.to_string();
                let content = read_text_no_bom(&safe_candidate)?;
                node.source = Some(content);
                node.source_path = Some(relative_posix_path(&safe_candidate, workspace_root));
                break;
            }
        }

        let init_meta = canonical.join("init.meta.json");
        if init_meta.is_file() {
            let safe_meta = confine_existing_path(workspace_root, &init_meta)?;
            apply_meta_file(&mut node, &safe_meta)?;
        }

        let mut entries: Vec<_> = fs::read_dir(&canonical)?.filter_map(|e| e.ok()).collect();
        entries.sort_by_key(|e| e.file_name());

        for entry in entries {
            let entry_path = entry.path();
            let file_name = entry.file_name().to_string_lossy().to_string();

            if file_name.starts_with('.')
                || file_name == "init.luau"
                || file_name == "init.lua"
                || file_name == "init.server.luau"
                || file_name == "init.server.lua"
                || file_name == "init.client.luau"
                || file_name == "init.client.lua"
                || file_name == "init.meta.json"
                || file_name.ends_with(".meta.json")
                || file_name == "node_modules"
                || file_name == "target"
            {
                continue;
            }

            if entry_path.is_dir() {
                let child = load_filesystem_node_inner(
                    &file_name,
                    &entry_path,
                    workspace_root,
                    depth + 1,
                    visited_dirs,
                    visited_projects,
                )?;
                node.merge_child(child);
            } else if let Some((child_name, mut child)) = try_load_directory_file(
                &entry_path,
                &file_name,
                workspace_root,
                depth + 1,
                visited_dirs,
                visited_projects,
            )? {
                let sibling_meta = canonical.join(format!("{child_name}.meta.json"));
                if sibling_meta.is_file() {
                    let safe_meta = confine_existing_path(workspace_root, &sibling_meta)?;
                    apply_meta_file(&mut child, &safe_meta)?;
                }
                node.merge_child(child);
            }
        }

        Ok(node)
    })();

    visited_dirs.remove(&canonical);
    result
}

fn try_load_directory_file(
    path: &Path,
    file_name: &str,
    workspace_root: &Path,
    depth: usize,
    visited_dirs: &mut BTreeSet<PathBuf>,
    visited_projects: &mut BTreeSet<PathBuf>,
) -> Result<Option<(String, VirtualNode)>> {
    if let Some(stem) = file_name
        .strip_suffix(".server.luau")
        .or_else(|| file_name.strip_suffix(".server.lua"))
    {
        let safe = confine_existing_path(workspace_root, path)?;
        let mut node = VirtualNode::new(stem, "Script");
        node.source = Some(read_text_no_bom(&safe)?);
        node.source_path = Some(relative_posix_path(&safe, workspace_root));
        return Ok(Some((stem.to_string(), node)));
    }

    if let Some(stem) = file_name
        .strip_suffix(".client.luau")
        .or_else(|| file_name.strip_suffix(".client.lua"))
    {
        let safe = confine_existing_path(workspace_root, path)?;
        let mut node = VirtualNode::new(stem, "LocalScript");
        node.source = Some(read_text_no_bom(&safe)?);
        node.source_path = Some(relative_posix_path(&safe, workspace_root));
        return Ok(Some((stem.to_string(), node)));
    }

    if let Some(stem) = file_name
        .strip_suffix(".luau")
        .or_else(|| file_name.strip_suffix(".lua"))
    {
        let safe = confine_existing_path(workspace_root, path)?;
        let mut node = VirtualNode::new(stem, "ModuleScript");
        node.source = Some(read_text_no_bom(&safe)?);
        node.source_path = Some(relative_posix_path(&safe, workspace_root));
        return Ok(Some((stem.to_string(), node)));
    }

    if let Some(stem) = file_name.strip_suffix(".model.json") {
        let safe = confine_existing_path(workspace_root, path)?;
        let node = load_json_model(stem, &safe)?;
        return Ok(Some((stem.to_string(), node)));
    }

    if let Some(stem) = file_name.strip_suffix(".project.json") {
        let mut node =
            load_rojo_project_inner(path, workspace_root, depth, visited_dirs, visited_projects)?;
        node.name = stem.to_string();
        return Ok(Some((stem.to_string(), node)));
    }

    if let Some(stem) = file_name.strip_suffix(".json") {
        let safe = confine_existing_path(workspace_root, path)?;
        let raw = read_text_no_bom(&safe)?;
        let val: Value = serde_json::from_str(&raw)?;
        let mut node = VirtualNode::new(stem, "ModuleScript");
        node.source = Some(format!("return {}", json_to_luau(&val, 0)?));
        node.source_path = Some(relative_posix_path(&safe, workspace_root));
        return Ok(Some((stem.to_string(), node)));
    }

    if let Some(stem) = file_name.strip_suffix(".txt") {
        let safe = confine_existing_path(workspace_root, path)?;
        let raw = read_text_no_bom(&safe)?;
        let mut node = VirtualNode::new(stem, "StringValue");
        node.properties
            .insert("Value".to_string(), Value::String(raw));
        return Ok(Some((stem.to_string(), node)));
    }

    if let Some(stem) = file_name
        .strip_suffix(".rbxm")
        .or_else(|| file_name.strip_suffix(".rbxmx"))
    {
        let mut node = dom::load_dom_file(path, workspace_root)?;
        node.name = stem.to_string();
        return Ok(Some((stem.to_string(), node)));
    }

    Ok(None)
}

fn load_file_node(
    name: &str,
    path: &Path,
    workspace_root: &Path,
    depth: usize,
    visited_dirs: &mut BTreeSet<PathBuf>,
    visited_projects: &mut BTreeSet<PathBuf>,
) -> Result<VirtualNode> {
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or(name);

    if let Some((_, mut node)) = try_load_directory_file(
        path,
        file_name,
        workspace_root,
        depth,
        visited_dirs,
        visited_projects,
    )? {
        node.name = name.to_string();
        return Ok(node);
    }

    anyhow::bail!("Unsupported Rojo file at $path: {}", path.display())
}

fn load_json_model(default_name: &str, path: &Path) -> Result<VirtualNode> {
    let raw = read_text_no_bom(path)?;
    let model: JsonModelNode = serde_json::from_str(&raw)?;
    convert_json_model(default_name, model, 0)
}

fn convert_json_model(
    default_name: &str,
    model: JsonModelNode,
    depth: usize,
) -> Result<VirtualNode> {
    if depth > MAX_ROJO_DEPTH {
        anyhow::bail!("JSON model nesting exceeds maximum depth ({MAX_ROJO_DEPTH})");
    }
    let mut node = VirtualNode::new(
        model.name.unwrap_or_else(|| default_name.to_string()),
        model.class_name,
    );
    if let Some(props) = model.properties {
        apply_properties(&mut node, &props);
    }
    if let Some(children) = model.children {
        for child in children {
            let fallback = child.class_name.clone();
            node.children
                .push(convert_json_model(&fallback, child, depth + 1)?);
        }
    }
    Ok(node)
}

fn apply_meta_file(node: &mut VirtualNode, path: &Path) -> Result<()> {
    let raw = read_text_no_bom(path)?;
    let meta: MetaFile = serde_json::from_str(&raw)?;
    if let Some(class_name) = meta.class_name {
        node.class_name = class_name;
    }
    if let Some(props) = meta.properties {
        apply_properties(node, &props);
    }
    Ok(())
}

fn apply_properties(node: &mut VirtualNode, props: &Map<String, Value>) {
    for (key, value) in props {
        if key == "Attributes" {
            if let Some(attr_obj) = value.as_object() {
                for (ak, av) in attr_obj {
                    node.attributes
                        .insert(ak.clone(), unwrap_rojo_typed_value(av));
                }
            }
            continue;
        }
        if key == "Tags" {
            if let Some(arr) = value.as_array() {
                for item in arr {
                    if let Some(tag) = item.as_str()
                        && !node.tags.iter().any(|t| t == tag)
                    {
                        node.tags.push(tag.to_string());
                    }
                }
            }
            continue;
        }
        node.properties
            .insert(key.clone(), unwrap_rojo_typed_value(value));
    }
}

fn unwrap_rojo_typed_value(val: &Value) -> Value {
    if let Some(obj) = val.as_object()
        && obj.len() == 1
        && let Some((type_name, inner)) = obj.iter().next()
    {
        match type_name.as_str() {
            "String" | "Bool" | "Int32" | "Int64" | "Float32" | "Float64" => {
                return inner.clone();
            }
            _ => {}
        }
    }
    val.clone()
}

fn json_to_luau(val: &Value, depth: usize) -> Result<String> {
    if depth > MAX_JSON_TO_LUAU_DEPTH {
        anyhow::bail!("JSON nesting exceeds maximum depth ({MAX_JSON_TO_LUAU_DEPTH})");
    }
    Ok(match val {
        Value::Null => "nil".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string()),
        Value::Array(items) => {
            let mut parts = Vec::with_capacity(items.len());
            for item in items {
                parts.push(json_to_luau(item, depth + 1)?);
            }
            format!("{{{}}}", parts.join(", "))
        }
        Value::Object(map) => {
            let mut parts = Vec::with_capacity(map.len());
            for (k, v) in map {
                let key_str = serde_json::to_string(k).unwrap_or_else(|_| "\"\"".to_string());
                parts.push(format!("[{key_str}] = {}", json_to_luau(v, depth + 1)?));
            }
            format!("{{{}}}", parts.join(", "))
        }
    })
}
