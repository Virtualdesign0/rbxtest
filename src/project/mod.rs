pub mod dom;
pub mod rojo;

use crate::runner::is_jest_test;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VirtualNode {
    pub name: String,
    pub class_name: String,
    /// Identifies the node when a property of another node points to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub referent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub properties: BTreeMap<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub attributes: BTreeMap<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<VirtualNode>,
}

impl VirtualNode {
    pub fn new(name: impl Into<String>, class_name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            class_name: class_name.into(),
            referent: None,
            source: None,
            source_path: None,
            properties: BTreeMap::new(),
            attributes: BTreeMap::new(),
            tags: Vec::new(),
            children: Vec::new(),
        }
    }

    pub fn merge_child(&mut self, child: VirtualNode) {
        if let Some(existing) = self.children.iter_mut().find(|c| c.name == child.name) {
            existing.merge_from(child);
        } else {
            self.children.push(child);
        }
    }

    pub fn merge_from(&mut self, other: VirtualNode) {
        if other.class_name != "Folder" || self.class_name == "Folder" {
            self.class_name = other.class_name;
        }
        if other.source.is_some() {
            self.source = other.source;
        }
        if other.source_path.is_some() {
            self.source_path = other.source_path;
        }
        for (k, v) in other.properties {
            self.properties.insert(k, v);
        }
        for (k, v) in other.attributes {
            self.attributes.insert(k, v);
        }
        for tag in other.tags {
            if !self.tags.contains(&tag) {
                self.tags.push(tag);
            }
        }
        for child in other.children {
            self.merge_child(child);
        }
    }
}

pub fn discover_project_file(root: &Path, explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return Some(if p.is_absolute() {
            p.to_path_buf()
        } else {
            root.join(p)
        });
    }

    let default_rojo = root.join("default.project.json");
    if default_rojo.is_file() {
        return Some(default_rojo);
    }

    if let Ok(entries) = std::fs::read_dir(root) {
        let mut candidates: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.is_file()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| {
                            n.ends_with(".project.json")
                                || n.ends_with(".rbxl")
                                || n.ends_with(".rbxlx")
                        })
                        .unwrap_or(false)
            })
            .collect();
        candidates.sort();
        if let Some(first) = candidates.into_iter().next() {
            return Some(first);
        }
    }

    None
}

pub fn confine_existing_path(workspace_root: &Path, candidate: &Path) -> Result<PathBuf> {
    let canonical_root = std::fs::canonicalize(workspace_root).with_context(|| {
        format!(
            "Workspace root does not exist: {}",
            workspace_root.display()
        )
    })?;
    let resolved = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        workspace_root.join(candidate)
    };
    let canonical_target = std::fs::canonicalize(&resolved)
        .with_context(|| format!("Path does not exist: {}", candidate.display()))?;
    if !canonical_target.starts_with(&canonical_root) {
        anyhow::bail!(
            "Access outside workspace root is not allowed: {}",
            candidate.display()
        );
    }
    Ok(canonical_target)
}

pub fn confine_new_path(workspace_root: &Path, candidate: &Path) -> Result<PathBuf> {
    let canonical_root = std::fs::canonicalize(workspace_root).with_context(|| {
        format!(
            "Workspace root does not exist: {}",
            workspace_root.display()
        )
    })?;
    let resolved = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        canonical_root.join(candidate)
    };
    let mut normalized = PathBuf::new();
    for component in resolved.components() {
        match component {
            std::path::Component::Prefix(p) => normalized.push(p.as_os_str()),
            std::path::Component::RootDir => normalized.push(component.as_os_str()),
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !normalized.pop() {
                    anyhow::bail!(
                        "Access outside workspace root is not allowed: {}",
                        candidate.display()
                    );
                }
            }
            std::path::Component::Normal(part) => normalized.push(part),
        }
    }

    let mut suffix = Vec::new();
    let mut ancestor = normalized.as_path();
    while !ancestor.exists() {
        if let Some(name) = ancestor.file_name() {
            suffix.push(name.to_os_string());
        } else {
            break;
        }
        match ancestor.parent() {
            Some(parent) => ancestor = parent,
            None => break,
        }
    }
    let canonical_ancestor = std::fs::canonicalize(ancestor)
        .with_context(|| format!("Path ancestor does not exist: {}", candidate.display()))?;
    if !canonical_ancestor.starts_with(&canonical_root) {
        anyhow::bail!(
            "Access outside workspace root is not allowed: {}",
            candidate.display()
        );
    }
    let mut final_path = canonical_ancestor;
    for part in suffix.into_iter().rev() {
        final_path.push(part);
    }
    if !final_path.starts_with(&canonical_root) {
        anyhow::bail!(
            "Access outside workspace root is not allowed: {}",
            candidate.display()
        );
    }
    Ok(final_path)
}

pub fn load_project_tree(project_path: &Path, workspace_root: &Path) -> Result<VirtualNode> {
    let confined = confine_existing_path(workspace_root, project_path)?;
    let ext = confined
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match ext.as_str() {
        "json" => rojo::load_rojo_project(&confined, workspace_root),
        "rbxl" | "rbxlx" | "rbxm" | "rbxmx" => dom::load_dom_file(&confined, workspace_root),
        _ => anyhow::bail!(
            "Unsupported project file format: {}",
            project_path.display()
        ),
    }
    .with_context(|| format!("Failed to load project from {}", project_path.display()))
}

pub fn is_dom_file(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("rbxl" | "rbxlx" | "rbxm" | "rbxmx")
    )
}

#[derive(Debug, Clone)]
pub struct DomScriptEntry {
    pub source_path: String,
    pub name: String,
    pub source: String,
}

#[derive(Debug, Clone)]
pub struct DomCmdrEntry {
    pub path: String,
    pub def_path: Option<String>,
    pub name: String,
}

fn is_vendor_node_name(name: &str) -> bool {
    matches!(
        name,
        "Packages"
            | "DevPackages"
            | "ServerPackages"
            | "roblox_packages"
            | "roblox_server_packages"
            | "luau_packages"
            | "lune_packages"
            | "node_modules"
    )
}

pub fn discover_dom_spec_modules(root: &VirtualNode) -> Vec<DomScriptEntry> {
    let mut out = Vec::new();
    collect_dom_script_modules(root, ".spec", &mut out);
    let mut tests = Vec::new();
    collect_dom_script_modules(root, ".test", &mut tests);
    out.extend(
        tests
            .into_iter()
            .filter(|entry| is_jest_test(&entry.source)),
    );
    out.sort_by(|a, b| a.source_path.cmp(&b.source_path));
    out
}

pub fn discover_dom_bench_modules(root: &VirtualNode) -> Vec<DomScriptEntry> {
    let mut out = Vec::new();
    collect_dom_script_modules(root, ".bench", &mut out);
    out.sort_by(|a, b| a.source_path.cmp(&b.source_path));
    out
}

fn collect_dom_script_modules(node: &VirtualNode, suffix: &str, out: &mut Vec<DomScriptEntry>) {
    if is_vendor_node_name(&node.name) {
        return;
    }
    if node.class_name == "ModuleScript"
        && node.name.ends_with(suffix)
        && let (Some(source_path), Some(source)) = (&node.source_path, &node.source)
        && source_path.contains("::")
    {
        out.push(DomScriptEntry {
            source_path: source_path.clone(),
            name: node.name.clone(),
            source: source.clone(),
        });
    }
    for child in &node.children {
        collect_dom_script_modules(child, suffix, out);
    }
}

pub fn discover_dom_cmdr_modules(root: &VirtualNode) -> Vec<DomCmdrEntry> {
    let mut out = Vec::new();
    collect_dom_cmdr_modules(root, &mut out);
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

fn collect_dom_cmdr_modules(node: &VirtualNode, out: &mut Vec<DomCmdrEntry>) {
    if is_vendor_node_name(&node.name) {
        return;
    }
    for child in &node.children {
        if child.class_name == "ModuleScript"
            && child.name.ends_with("TestServer")
            && let Some(source_path) = &child.source_path
            && source_path.contains("::")
        {
            let stem = child.name.strip_suffix("Server").unwrap_or(&child.name);
            let def_path = node
                .children
                .iter()
                .find(|sibling| {
                    sibling.class_name == "ModuleScript"
                        && sibling.name == stem
                        && sibling
                            .source_path
                            .as_deref()
                            .map(|p| p.contains("::"))
                            .unwrap_or(false)
                })
                .and_then(|sibling| sibling.source_path.clone());
            out.push(DomCmdrEntry {
                path: source_path.clone(),
                def_path,
                name: stem.to_string(),
            });
        }
        collect_dom_cmdr_modules(child, out);
    }
}

pub fn strip_windows_verbatim(raw: &str) -> &str {
    raw.strip_prefix("\\\\?\\")
        .or_else(|| raw.strip_prefix("//?/"))
        .unwrap_or(raw)
}

pub fn relative_posix_path(path: &Path, root: &Path) -> String {
    let clean_path = path.to_string_lossy().replace('\\', "/");
    let clean_root = root.to_string_lossy().replace('\\', "/");
    let p_norm = strip_windows_verbatim(&clean_path);
    let r_norm = strip_windows_verbatim(&clean_root).trim_end_matches('/');
    if let Some(stripped) = p_norm.strip_prefix(r_norm) {
        let trimmed = stripped.trim_start_matches('/');
        if !trimmed.is_empty() && (stripped.starts_with('/') || r_norm.is_empty()) {
            return trimmed.to_string();
        }
    }
    let rel = path.strip_prefix(root).unwrap_or(path);
    let fallback = rel.to_string_lossy().replace('\\', "/");
    strip_windows_verbatim(&fallback).to_string()
}

pub fn build_tree_from_roots(
    roots: &BTreeMap<String, PathBuf>,
    workspace_root: &Path,
) -> Result<VirtualNode> {
    let mut dm = VirtualNode::new("DataModel", "DataModel");
    for (mount_path, fs_rel) in roots {
        let full = if fs_rel.is_absolute() {
            fs_rel.clone()
        } else {
            workspace_root.join(fs_rel)
        };
        let segments: Vec<&str> = mount_path
            .split(['.', '/'])
            .filter(|s| !s.is_empty())
            .collect();
        let Some(&leaf_name) = segments.last() else {
            continue;
        };
        let leaf = rojo::load_filesystem_node(leaf_name, &full, workspace_root)?;
        insert_at_path(&mut dm, &segments, leaf);
    }
    Ok(dm)
}

fn insert_at_path(root: &mut VirtualNode, segments: &[&str], leaf: VirtualNode) {
    if segments.len() == 1 {
        root.merge_child(leaf);
        return;
    }
    let head = segments[0];
    if let Some(existing) = root.children.iter_mut().find(|c| c.name == head) {
        insert_at_path(existing, &segments[1..], leaf);
    } else {
        let mut container = VirtualNode::new(head, head);
        insert_at_path(&mut container, &segments[1..], leaf);
        root.children.push(container);
    }
}
