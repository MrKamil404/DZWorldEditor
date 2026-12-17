//! Reads and writes Terrain Builder's `layers.cfg`.
use crate::world::SurfaceLayer;
use anyhow::{ensure, Result};
use std::collections::HashMap;

pub(crate) fn strip_comments(text: &str) -> String {
    text.lines().map(|l| l.split("//").next().unwrap_or("")).collect::<Vec<_>>().join("\n")
}

/// Text inside the first `class <name> { ... }` block.
pub(crate) fn block<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let lower = text.to_ascii_lowercase();
    let key = format!("class {}", name.to_ascii_lowercase());
    let mut from = 0;
    loop {
        let at = lower[from..].find(&key)? + from;
        let after = at + key.len();
        let next = lower[after..].chars().next()?;
        if next.is_alphanumeric() || next == '_' {
            from = after;
            continue;
        }
        let open = lower[after..].find('{')? + after;
        let mut depth = 0;
        for (i, c) in text[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(&text[open + 1..open + i]);
                    }
                }
                _ => {}
            }
        }
        return None;
    }
}

/// Direct child classes of a block as (name, body).
pub(crate) fn children(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("class ") {
        let after = &rest[at + 6..];
        let name: String = after.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        let Some(open) = after.find('{') else { break };
        // A forward declaration such as `class Base;` has no body.
        if after.find(';').is_some_and(|semi| semi < open) {
            rest = &after[name.len()..];
            continue;
        }
        let mut depth = 0;
        let mut end = None;
        for (i, c) in after[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = Some(open + i);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(end) = end else { break };
        out.push((name, after[open + 1..end].to_string()));
        rest = &after[end..];
    }
    out
}

pub(crate) fn field(body: &str, key: &str) -> Option<String> {
    for stmt in body.split(';') {
        let Some((k, v)) = stmt.split_once('=') else { continue };
        if k.trim().eq_ignore_ascii_case(key) {
            return Some(v.trim().trim_matches('"').trim_start_matches('\\').to_string());
        }
    }
    None
}

/// Items of an array field such as `names[] = {"a", "b"};`.
pub(crate) fn array(body: &str, key: &str) -> Vec<String> {
    let lower = body.to_ascii_lowercase();
    let Some(at) = lower.find(&format!("{}[]", key.to_ascii_lowercase())) else { return Vec::new() };
    let Some(open) = body[at..].find('{') else { return Vec::new() };
    let Some(close) = body[at + open..].find('}') else { return Vec::new() };
    body[at + open + 1..at + open + close].split(',').map(|v| v.trim().trim_matches('"').to_string()).filter(|v| !v.is_empty()).collect()
}

pub fn parse(text: &str) -> Result<Vec<SurfaceLayer>> {
    let text = strip_comments(text);
    let layers = block(&text, "Layers").unwrap_or(&text);
    let mut colors: HashMap<String, [u8; 3]> = HashMap::new();
    if let Some(c) = block(&text, "Legend").and_then(|l| block(l, "Colors")) {
        for stmt in c.split(';') {
            let Some((k, v)) = stmt.split_once('=') else { continue };
            let name = k.trim().trim_end_matches("[]").trim().to_ascii_lowercase();
            let digits: Vec<u8> = v.split(|ch: char| !ch.is_ascii_digit()).filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).collect();
            if digits.len() >= 3 {
                colors.insert(name, [digits[0], digits[1], digits[2]]);
            }
        }
    }
    let mut out = Vec::new();
    for (name, body) in children(layers) {
        if name.eq_ignore_ascii_case("Legend") {
            continue;
        }
        let Some(material) = field(&body, "material").filter(|m| !m.trim().is_empty()) else { continue };
        // Many maps name only the material: its colour texture lies beside it as `<name>_ca`.
        let texture = field(&body, "texture").filter(|t| !t.trim().is_empty()).unwrap_or_else(|| {
            let stem = material.trim();
            let stem = stem.strip_suffix(".rvmat").or_else(|| stem.strip_suffix(".RVMAT")).unwrap_or(stem);
            format!("{stem}_ca.paa")
        });
        let color = colors.get(&name.to_ascii_lowercase()).copied().unwrap_or_else(|| {
            let used: Vec<[u8; 3]> = out.iter().map(|l: &SurfaceLayer| l.color).chain(colors.values().copied()).collect();
            crate::world::free_layer_colour(&used)
        });
        out.push(SurfaceLayer { name, texture, material, color });
    }
    ensure!(!out.is_empty(), "layers.cfg has no usable layers");
    Ok(out)
}

pub fn write(layers: &[SurfaceLayer], legend_picture: &str) -> String {
    let mut s = String::from("class Layers\n{\n");
    for l in layers {
        s += &format!("\tclass {}\n\t{{\n\t\ttexture = \"{}\";\n\t\tmaterial = \"{}\";\n\t}};\n", l.name, l.texture, l.material);
    }
    s += &format!("}};\nclass Legend\n{{\n\tpicture=\"{legend_picture}\";\n\tclass Colors\n\t{{\n");
    for l in layers {
        s += &format!("\t\t{}[]={{{{{},{},{}}}}};\n", l.name, l.color[0], l.color[1], l.color[2]);
    }
    s += "\t};\n};\n";
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &str = r#"class Layers
{
	class grass // comment
	{
		texture = "DZ\surfaces\data\terrain\cp_grass_ca.paa";
		material = "DZ\surfaces\data\terrain\cp_grass.rvmat";
	};
	class rock
	{
		texture = "DZ\surfaces\data\terrain\cp_rock_ca.paa";
		material = "DZ\surfaces\data\terrain\cp_rock.rvmat";
	};
};
class Legend
{
	picture="x.png";
	class Colors
	{
		grass[]={{0,255,0}};
		rock[]={{255,0,0}};
	};
};"#;
    #[test]
    fn a_layer_with_only_a_material_takes_the_colour_texture_beside_it() {
        let text = r#"class Layers
{
	class cp_gravel { material = "DZ\surfaces\data\terrain\cp_gravel.rvmat"; };
	class utes_concrete { texture = ""; material = "samples\test_terrain\data\surfaces\data\utes_concrete.rvmat"; };
};
class Legend { class Colors { cp_gravel[]={{127,127,127}}; }; };"#;
        let l = parse(text).unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].texture, r"DZ\surfaces\data\terrain\cp_gravel_ca.paa");
        assert_eq!(l[0].color, [127, 127, 127]);
        assert_eq!(l[1].texture, r"samples\test_terrain\data\surfaces\data\utes_concrete_ca.paa");
    }
    #[test]
    fn parses_layers_and_colours() {
        let l = parse(SAMPLE).unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].name, "grass");
        assert_eq!(l[1].color, [255, 0, 0]);
        assert!(l[1].material.ends_with("cp_rock.rvmat"));
    }
    #[test]
    fn written_file_parses_back() {
        let l = parse(SAMPLE).unwrap();
        assert_eq!(parse(&write(&l, "a.png")).unwrap(), l);
    }
}
