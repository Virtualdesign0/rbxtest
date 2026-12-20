use crate::project::{VirtualNode, relative_posix_path};
use anyhow::{Context, Result};
use rbx_dom_weak::types::{Ref, Variant};
use rbx_dom_weak::{Instance, WeakDom};
use serde_json::{Value, json};
use std::fs;
use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

const RBX_BINARY_MAGIC: &[u8; 8] = b"<roblox!";
const RBX_BINARY_SIGNATURE: &[u8; 6] = b"\x89\xff\x0d\x0a\x1a\x0a";
const RBX_BINARY_HEADER_LEN: usize = 32;
const RBX_CHUNK_HEADER_LEN: usize = 16;
const MAX_BINARY_TYPES: u32 = 16_384;
const MAX_BINARY_INSTANCES: u32 = 2_000_000;
const MAX_CHUNK_UNCOMPRESSED_BYTES: usize = 64 * 1024 * 1024;
const MAX_TOTAL_UNCOMPRESSED_BYTES: usize = 256 * 1024 * 1024;
const MAX_CHUNKS: usize = 65_536;
const MAX_DOM_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_DOM_DEPTH: usize = 128;
const MAX_DOM_INSTANCES: usize = 500_000;
const MAX_XML_NESTING: usize = 256;

fn validate_xml_container(bytes: &[u8], label: &str) -> Result<()> {
    let mut i = 0usize;
    let mut depth = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let rest = &bytes[i..];
        if rest.starts_with(b"<!--") {
            match rest[4..].windows(3).position(|w| w == b"-->") {
                Some(pos) => i += 4 + pos + 3,
                None => anyhow::bail!("Unterminated XML comment ({label})"),
            }
            continue;
        }
        if rest.starts_with(b"<![CDATA[") {
            match rest[9..].windows(3).position(|w| w == b"]]>") {
                Some(pos) => i += 9 + pos + 3,
                None => anyhow::bail!("Unterminated XML CDATA section ({label})"),
            }
            continue;
        }
        if rest.len() >= 9 && rest[..9].eq_ignore_ascii_case(b"<!doctype") {
            anyhow::bail!("XML DOCTYPE declarations are disallowed ({label})");
        }
        if rest.len() >= 8 && rest[..8].eq_ignore_ascii_case(b"<!entity") {
            anyhow::bail!("XML ENTITY declarations are disallowed ({label})");
        }
        if rest.starts_with(b"<?") {
            match rest[2..].windows(2).position(|w| w == b"?>") {
                Some(pos) => i += 2 + pos + 2,
                None => anyhow::bail!("Unterminated XML processing instruction ({label})"),
            }
            continue;
        }
        if rest.starts_with(b"<!") {
            match rest[2..].iter().position(|&b| b == b'>') {
                Some(pos) => i += 2 + pos + 1,
                None => anyhow::bail!("Unterminated XML declaration ({label})"),
            }
            continue;
        }
        let is_close = rest.starts_with(b"</");
        let mut j = i + 1;
        let mut quote: Option<u8> = None;
        let mut self_closing = false;
        while j < bytes.len() {
            let b = bytes[j];
            if let Some(q) = quote {
                if b == q {
                    quote = None;
                }
            } else if b == b'"' || b == b'\'' {
                quote = Some(b);
            } else if b == b'>' {
                if !is_close && j > i + 1 && bytes[j - 1] == b'/' {
                    self_closing = true;
                }
                break;
            }
            j += 1;
        }
        if j >= bytes.len() {
            anyhow::bail!("Unterminated XML tag ({label})");
        }
        if is_close {
            depth = depth.saturating_sub(1);
        } else if !self_closing {
            depth += 1;
            if depth > MAX_XML_NESTING {
                anyhow::bail!("XML nesting depth exceeds limit ({MAX_XML_NESTING}) ({label})");
            }
        }
        i = j + 1;
    }
    Ok(())
}

fn validate_binary_container(bytes: &[u8], label: &str) -> Result<()> {
    if bytes.len() < RBX_BINARY_HEADER_LEN {
        anyhow::bail!("Binary Roblox header too short ({label})");
    }
    if &bytes[0..8] != RBX_BINARY_MAGIC || &bytes[8..14] != RBX_BINARY_SIGNATURE {
        anyhow::bail!("Invalid binary Roblox magic header ({label})");
    }
    let version = u16::from_le_bytes([bytes[14], bytes[15]]);
    if version != 0 {
        anyhow::bail!("Unsupported binary Roblox version {version} ({label})");
    }
    let num_types = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let num_instances = u32::from_le_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if bytes[24..32] != [0u8; 8] {
        anyhow::bail!("Invalid binary Roblox reserved header bytes ({label})");
    }
    if num_types > MAX_BINARY_TYPES {
        anyhow::bail!("Binary Roblox file declares too many types: {num_types} ({label})");
    }
    if num_instances > MAX_BINARY_INSTANCES {
        anyhow::bail!("Binary Roblox file declares too many instances: {num_instances} ({label})");
    }
    let payload_bytes = bytes.len().saturating_sub(RBX_BINARY_HEADER_LEN) as u64;
    if u64::from(num_types) > payload_bytes.saturating_mul(64).saturating_add(64)
        || u64::from(num_instances) > payload_bytes.saturating_mul(1024).saturating_add(64)
    {
        anyhow::bail!("Binary Roblox header counts exceed plausible payload size ({label})");
    }

    let mut offset = RBX_BINARY_HEADER_LEN;
    let mut chunk_count = 0usize;
    let mut total_uncompressed = 0usize;
    while offset < bytes.len() {
        if chunk_count >= MAX_CHUNKS {
            anyhow::bail!("Binary Roblox file exceeds maximum chunk count ({label})");
        }
        let header_end = offset
            .checked_add(RBX_CHUNK_HEADER_LEN)
            .ok_or_else(|| anyhow::anyhow!("Binary Roblox chunk offset overflow ({label})"))?;
        if header_end > bytes.len() {
            anyhow::bail!("Truncated binary Roblox chunk header ({label})");
        }
        let name = &bytes[offset..offset + 4];
        let compressed_len = u32::from_le_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]) as usize;
        let len = u32::from_le_bytes([
            bytes[offset + 8],
            bytes[offset + 9],
            bytes[offset + 10],
            bytes[offset + 11],
        ]) as usize;
        let reserved = u32::from_le_bytes([
            bytes[offset + 12],
            bytes[offset + 13],
            bytes[offset + 14],
            bytes[offset + 15],
        ]);
        if reserved != 0 {
            anyhow::bail!("Invalid binary Roblox chunk reserved bytes: {reserved} ({label})");
        }
        if compressed_len > 0 && compressed_len < 4 {
            anyhow::bail!("Invalid binary Roblox compressed chunk length ({label})");
        }
        if len > MAX_CHUNK_UNCOMPRESSED_BYTES {
            anyhow::bail!("Binary Roblox chunk exceeds uncompressed limit: {len} bytes ({label})");
        }
        let payload_len = if compressed_len == 0 {
            len
        } else {
            compressed_len
        };
        let chunk_end = header_end
            .checked_add(payload_len)
            .ok_or_else(|| anyhow::anyhow!("Binary Roblox chunk size overflow ({label})"))?;
        if chunk_end > bytes.len() {
            anyhow::bail!("Truncated binary Roblox chunk payload ({label})");
        }
        total_uncompressed = total_uncompressed.saturating_add(len);
        if total_uncompressed > MAX_TOTAL_UNCOMPRESSED_BYTES {
            anyhow::bail!("Binary Roblox total uncompressed size exceeds limit ({label})");
        }
        offset = chunk_end;
        chunk_count += 1;
        if name == b"END\0" {
            break;
        }
    }

    Ok(())
}

pub fn load_dom_bytes(bytes: &[u8], ext: &str, label: &str) -> Result<VirtualNode> {
    if bytes.len() as u64 > MAX_DOM_FILE_BYTES {
        anyhow::bail!(
            "DOM data exceeds {} byte limit ({label})",
            MAX_DOM_FILE_BYTES
        );
    }
    let ext_lower = ext.to_ascii_lowercase();
    if ext_lower == "rbxl" || ext_lower == "rbxm" {
        validate_binary_container(bytes, label)?;
    } else if ext_lower == "rbxlx" || ext_lower == "rbxmx" {
        validate_xml_container(bytes, label)?;
    }
    let label_owned = label.to_string();
    let result = catch_unwind(AssertUnwindSafe(|| {
        let cursor = Cursor::new(bytes);
        load_dom_reader(cursor, &ext_lower, &label_owned)
    }));
    match result {
        Ok(inner) => inner,
        Err(payload) => {
            let reason = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("unknown parser panic");
            anyhow::bail!("DOM parser panicked while reading {label}: {reason}");
        }
    }
}

pub fn load_dom_file(path: &Path, workspace_root: &Path) -> Result<VirtualNode> {
    let confined = crate::project::confine_existing_path(workspace_root, path)?;
    let meta = fs::metadata(&confined)
        .with_context(|| format!("Could not stat DOM file {}", path.display()))?;
    if !meta.is_file() {
        anyhow::bail!("DOM path is not a regular file: {}", path.display());
    }
    if meta.len() > MAX_DOM_FILE_BYTES {
        anyhow::bail!(
            "DOM file exceeds {} byte limit: {}",
            MAX_DOM_FILE_BYTES,
            path.display()
        );
    }
    let bytes = fs::read(&confined)
        .with_context(|| format!("Could not read DOM file {}", path.display()))?;
    let ext = confined
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let rel_base = relative_posix_path(&confined, workspace_root);
    load_dom_bytes(&bytes, &ext, &rel_base)
        .with_context(|| format!("Failed to parse DOM file {}", path.display()))
}

fn load_dom_reader<R: std::io::Read + std::io::Seek>(
    reader: R,
    ext_lower: &str,
    rel_base: &str,
) -> Result<VirtualNode> {
    let dom = match ext_lower {
        "rbxl" | "rbxm" => rbx_binary::from_reader(reader)
            .with_context(|| format!("Failed to parse binary Roblox data ({rel_base})"))?,
        "rbxlx" | "rbxmx" => rbx_xml::from_reader_default(reader)
            .with_context(|| format!("Failed to parse XML Roblox data ({rel_base})"))?,
        _ => anyhow::bail!("Unsupported DOM extension: .{ext_lower}"),
    };

    let root_inst = dom.root();
    let mut count = 0usize;

    if (ext_lower == "rbxm" || ext_lower == "rbxmx") && root_inst.children().len() == 1 {
        let child_ref = root_inst.children()[0];
        return convert_instance(&dom, child_ref, rel_base, "", 0, &mut count);
    }

    let mut root = VirtualNode::new("DataModel", "DataModel");
    for &child_ref in root_inst.children() {
        root.children.push(convert_instance(
            &dom, child_ref, rel_base, "", 1, &mut count,
        )?);
    }
    Ok(root)
}

fn convert_instance(
    dom: &WeakDom,
    r: Ref,
    dom_file: &str,
    parent_path: &str,
    depth: usize,
    count: &mut usize,
) -> Result<VirtualNode> {
    if depth > MAX_DOM_DEPTH {
        anyhow::bail!("DOM instance depth exceeds limit ({MAX_DOM_DEPTH}) ({dom_file})");
    }
    if *count >= MAX_DOM_INSTANCES {
        anyhow::bail!("DOM instance count exceeds limit ({MAX_DOM_INSTANCES}) ({dom_file})");
    }
    *count += 1;
    let inst: &Instance = dom
        .get_by_ref(r)
        .ok_or_else(|| anyhow::anyhow!("Invalid WeakDom instance ref ({dom_file})"))?;
    let current_path = if parent_path.is_empty() {
        inst.name.clone()
    } else {
        format!("{parent_path}/{}", inst.name)
    };

    let mut node = VirtualNode::new(inst.name.clone(), inst.class.to_string());

    for (prop_name, variant) in &inst.properties {
        let key = prop_name.as_str();
        if key == "Source"
            && let Variant::String(src) = variant
        {
            node.source = Some(src.clone());
            node.source_path = Some(format!("{dom_file}::{current_path}"));
            continue;
        }
        if key == "Attributes"
            && let Variant::Attributes(attrs) = variant
        {
            for (ak, av) in attrs.iter() {
                if let Some(jv) = variant_to_json(av) {
                    node.attributes.insert(ak.to_string(), jv);
                }
            }
            continue;
        }
        if key == "Tags"
            && let Variant::Tags(tags) = variant
        {
            for tag in tags.iter() {
                node.tags.push(tag.to_string());
            }
            continue;
        }
        if let Some(jv) = variant_to_json(variant) {
            node.properties.insert(key.to_string(), jv);
        }
    }

    for &child_ref in inst.children() {
        node.children.push(convert_instance(
            dom,
            child_ref,
            dom_file,
            &current_path,
            depth + 1,
            count,
        )?);
    }

    Ok(node)
}

fn variant_to_json(v: &Variant) -> Option<Value> {
    match v {
        Variant::Bool(b) => Some(Value::Bool(*b)),
        Variant::Float32(f) => serde_json::Number::from_f64(*f as f64).map(Value::Number),
        Variant::Float64(f) => serde_json::Number::from_f64(*f).map(Value::Number),
        Variant::Int32(i) => Some(json!(*i)),
        Variant::Int64(i) => Some(json!(*i)),
        Variant::String(s) => Some(Value::String(s.clone())),
        Variant::Vector3(vec) => Some(json!({
            "__type": "Vector3",
            "x": vec.x,
            "y": vec.y,
            "z": vec.z
        })),
        Variant::Vector2(vec) => Some(json!({
            "__type": "Vector2",
            "x": vec.x,
            "y": vec.y
        })),
        Variant::Color3(c) => Some(json!({
            "__type": "Color3",
            "r": c.r,
            "g": c.g,
            "b": c.b
        })),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_empty_header(num_types: u32, num_instances: u32) -> Vec<u8> {
        let mut buf = Vec::with_capacity(32);
        buf.extend_from_slice(RBX_BINARY_MAGIC);
        buf.extend_from_slice(RBX_BINARY_SIGNATURE);
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&num_types.to_le_bytes());
        buf.extend_from_slice(&num_instances.to_le_bytes());
        buf.extend_from_slice(&[0u8; 8]);
        buf
    }

    #[test]
    fn rejects_binary_header_preallocation_bomb() {
        let mut bomb = valid_empty_header(u32::MAX, u32::MAX);
        bomb.extend_from_slice(b"INST");
        assert!(load_dom_bytes(&bomb, "rbxl", "bomb.rbxl").is_err());
    }

    #[test]
    fn rejects_binary_chunk_bombs_and_malformed_reserved_bytes() {
        let mut big_chunk = valid_empty_header(0, 0);
        big_chunk.extend_from_slice(b"META");
        big_chunk.extend_from_slice(&0u32.to_le_bytes());
        big_chunk.extend_from_slice(&u32::MAX.to_le_bytes());
        big_chunk.extend_from_slice(&0u32.to_le_bytes());
        assert!(load_dom_bytes(&big_chunk, "rbxm", "big.rbxm").is_err());

        let mut short_compressed = valid_empty_header(0, 0);
        short_compressed.extend_from_slice(b"META");
        short_compressed.extend_from_slice(&2u32.to_le_bytes());
        short_compressed.extend_from_slice(&16u32.to_le_bytes());
        short_compressed.extend_from_slice(&0u32.to_le_bytes());
        short_compressed.extend_from_slice(&[0u8; 2]);
        assert!(load_dom_bytes(&short_compressed, "rbxl", "short.rbxl").is_err());

        let mut bad_reserved = valid_empty_header(0, 0);
        bad_reserved.extend_from_slice(b"END\0");
        bad_reserved.extend_from_slice(&0u32.to_le_bytes());
        bad_reserved.extend_from_slice(&0u32.to_le_bytes());
        bad_reserved.extend_from_slice(&1u32.to_le_bytes());
        assert!(load_dom_bytes(&bad_reserved, "rbxl", "res.rbxl").is_err());
    }
}
