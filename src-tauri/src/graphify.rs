use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

use serde::Deserialize;

use crate::memory_recall::MemoryReference;

const MAX_GRAPH_BYTES: usize = 1024 * 1024;

#[derive(Clone, serde::Serialize)]
pub(crate) struct GraphRelationship {
    from_path: String,
    relation: String,
    confidence: &'static str,
}

#[derive(Deserialize)]
struct Graph {
    nodes: Vec<Node>,
    #[serde(alias = "edges")]
    links: Vec<Link>,
}

#[derive(Deserialize, Eq, Hash, PartialEq)]
#[serde(untagged)]
enum NodeId {
    Text(String),
    Number(i64),
}

#[derive(Deserialize)]
struct Node {
    id: NodeId,
    source_file: Option<String>,
}

#[derive(Deserialize)]
struct Link {
    source: NodeId,
    target: NodeId,
    relation: Option<String>,
    confidence: Option<String>,
}

pub(crate) enum GraphReadError {
    Unreadable,
    Invalid,
    TooLarge,
}

fn read_graph_bytes(reader: impl Read) -> Result<Vec<u8>, GraphReadError> {
    let mut bytes = Vec::new();
    reader
        .take((MAX_GRAPH_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| GraphReadError::Unreadable)?;
    if bytes.len() > MAX_GRAPH_BYTES {
        return Err(GraphReadError::TooLarge);
    }
    Ok(bytes)
}

fn parse_graph(bytes: &[u8]) -> Result<Graph, GraphReadError> {
    let json = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    serde_json::from_slice(json).map_err(|_| GraphReadError::Invalid)
}

fn read_graph(reader: impl Read) -> Result<Graph, GraphReadError> {
    parse_graph(&read_graph_bytes(reader)?)
}

pub(crate) fn read_rebuilt_export(
    reader: impl Read,
    filenames: impl IntoIterator<Item = String>,
) -> Result<Vec<u8>, String> {
    use std::collections::HashSet;

    let bytes = read_graph_bytes(reader).map_err(|error| match error {
        GraphReadError::TooLarge => "The rebuilt export exceeds EVR’s 1 MiB limit.",
        _ => "Could not read the rebuilt export.",
    })?;
    let graph = parse_graph(&bytes).map_err(|_| "The rebuilt export has an invalid format.")?;

    let sources: HashSet<_> = graph
        .nodes
        .iter()
        .filter_map(|node| node.source_file.as_deref())
        .map(source_key)
        .collect();

    for filename in filenames {
        if !sources.contains(&source_key(&filename)) {
            return Err(format!(
                "The rebuilt export is missing {filename}. Check the Graphify output and run it again."
            ));
        }
    }

    Ok(bytes)
}

pub(crate) struct GraphSummary {
    pub nodes: usize,
    pub links: usize,
    pub source_filenames: std::collections::HashSet<String>,
}

pub(crate) fn graph_summary(
    reader: impl Read,
    folder: &Path,
) -> Result<GraphSummary, GraphReadError> {
    let graph = read_graph(reader)?;
    let absolute_prefix = source_key(&format!("{}/", folder.display()));
    let relative_prefix = source_key("EVR Memory/");

    let source_filenames = graph
        .nodes
        .iter()
        .filter_map(|node| node.source_file.as_deref())
        .map(source_key)
        .filter_map(|source| {
            let filename = source
                .strip_prefix(absolute_prefix.as_str())
                .or_else(|| source.strip_prefix(relative_prefix.as_str()))
                .unwrap_or(&source);
            (!filename.contains('/')).then(|| filename.to_owned())
        })
        .collect();

    Ok(GraphSummary {
        nodes: graph.nodes.len(),
        links: graph.links.len(),
        source_filenames,
    })
}

pub(crate) fn approved_note_pairs(
    reader: impl Read,
    folder: &Path,
    paths: &[&str],
) -> Result<Vec<[String; 2]>, GraphReadError> {
    let graph = read_graph(reader)?;
    let mut sources = HashMap::new();

    for &path in paths {
        let Some((_, filename)) = path.rsplit_once('/') else {
            continue;
        };
        sources.insert(source_key(filename), path);
        sources.insert(source_key(path), path);
        sources.insert(source_key(&folder.join(filename).to_string_lossy()), path);
    }

    let nodes: HashMap<_, _> = graph
        .nodes
        .into_iter()
        .filter_map(|node| {
            let key = source_key(node.source_file.as_deref()?);
            Some((node.id, *sources.get(&key)?))
        })
        .collect();

    let mut pairs = std::collections::BTreeSet::new();
    for link in graph.links {
        let (Some(&left), Some(&right)) = (nodes.get(&link.source), nodes.get(&link.target)) else {
            continue;
        };
        let Some(relation) = link.relation else {
            continue;
        };

        if left == right
            || !matches!(link.confidence.as_deref(), Some("EXTRACTED" | "INFERRED"))
            || relation.is_empty()
            || relation.len() > 48
            || !relation
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        {
            continue;
        }

        pairs.insert([left.min(right).to_owned(), left.max(right).to_owned()]);
    }

    Ok(pairs.into_iter().collect())
}

pub(crate) fn linked_memory(
    reader: impl Read,
    folder: &Path,
    seed: &MemoryReference,
    approved: &[MemoryReference],
) -> Option<MemoryReference> {
    let graph = read_graph(reader).ok()?;

    let mut by_source = HashMap::new();
    for note in approved {
        let Some((_, filename)) = note.path.rsplit_once('/') else {
            continue;
        };
        by_source.insert(source_key(filename), note);
        by_source.insert(source_key(&note.path), note);
        by_source.insert(source_key(&folder.join(filename).to_string_lossy()), note);
    }

    let by_node: HashMap<_, _> = graph
        .nodes
        .into_iter()
        .filter_map(|node| {
            let source = source_key(node.source_file.as_deref()?);
            Some((node.id, *by_source.get(&source)?))
        })
        .collect();

    let mut neighbors: Vec<_> = graph
        .links
        .into_iter()
        .filter_map(|link| {
            let left = *by_node.get(&link.source)?;
            let right = *by_node.get(&link.target)?;
            let other = if left.path == seed.path && right.path != seed.path {
                right
            } else if right.path == seed.path && left.path != seed.path {
                left
            } else {
                return None;
            };

            let (rank, confidence) = match link.confidence.as_deref()? {
                "EXTRACTED" => (2, "EXTRACTED"),
                "INFERRED" => (1, "INFERRED"),
                _ => return None,
            };
            let relation = link.relation?;
            if relation.is_empty()
                || relation.len() > 48
                || !relation
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
            {
                return None;
            }

            Some((rank, other, relation, confidence))
        })
        .collect();

    neighbors.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| left.1.path.cmp(&right.1.path))
            .then_with(|| left.2.cmp(&right.2))
    });

    let (_, other, relation, confidence) = neighbors.into_iter().next()?;
    let mut note = (*other).clone();
    note.via_graphify = Some(GraphRelationship {
        from_path: seed.path.clone(),
        relation,
        confidence,
    });
    Some(note)
}

fn source_key(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    let normalized = normalized.strip_prefix("//?/").unwrap_or(&normalized);
    let normalized = normalized.strip_prefix("./").unwrap_or(normalized);

    if cfg!(windows) {
        normalized.to_ascii_lowercase()
    } else {
        normalized.to_owned()
    }
}
