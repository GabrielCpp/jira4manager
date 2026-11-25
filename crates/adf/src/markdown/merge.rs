use std::collections::{HashSet, VecDeque};

use serde_json::Value;

use super::read::Parsed;
use super::source_lines;
use super::write::{Written, render};
use crate::node::{children, kind};

const CONTAINERS: [&str; 5] = [
    "bulletList",
    "orderedList",
    "listItem",
    "taskList",
    "blockquote",
];

struct Texts<'a> {
    new: Vec<&'a str>,
    old: Vec<String>,
}

pub(super) fn over(parsed: Vec<Parsed>, opened: &[Value], text: &str) -> Vec<Value> {
    let rendered = render(opened);
    let texts = Texts {
        new: source_lines(text).collect(),
        old: rendered.lines,
    };
    let mut content = merged(parsed, opened, &rendered.written, &texts);
    drop_repeated_ids(&mut content, &mut HashSet::new());
    content
}

fn key<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut found: Vec<&str> = lines.collect();
    while found.last().is_some_and(|line| line.trim().is_empty()) {
        found.pop();
    }
    found
}

fn merged(new: Vec<Parsed>, old: &[Value], written: &[Written], texts: &Texts<'_>) -> Vec<Value> {
    let (new, placeholders): (Vec<Parsed>, Vec<Parsed>) =
        new.into_iter().partition(|child| !child.lines.is_empty());
    let visible: Vec<usize> = (0..old.len())
        .filter(|at| written.get(*at).is_some_and(|held| !held.lines.is_empty()))
        .collect();
    let new_keys: Vec<Vec<&str>> = new
        .iter()
        .map(|child| {
            let lines = child.lines.iter().filter_map(|at| texts.new.get(*at));
            key(lines.copied())
        })
        .collect();
    let old_keys: Vec<Vec<&str>> = visible
        .iter()
        .map(|at| {
            let lines = written.get(*at).map(|held| held.lines.clone());
            let lines = lines
                .and_then(|lines| texts.old.get(lines))
                .unwrap_or_default();
            key(lines.iter().map(String::as_str))
        })
        .collect();
    let matches = common(new.len(), visible.len(), |n, o| {
        !new_keys[n].is_empty()
            && new_keys[n] == old_keys[o]
            && kind(&new[n].value) == kind(&old[visible[o]])
    });
    let mut sources = partners(&new, old, &visible, &matches);
    let mut taken = vec![false; new.len()];
    for (n, o) in &matches {
        sources[*n] = Some(visible[*o]);
        taken[*n] = true;
    }
    let kept = kept_invisible(old.len(), &visible, &sources);
    let mut out = Vec::new();
    for (invisible, _) in kept.iter().filter(|(_, before)| *before == 0) {
        out.push(old[*invisible].clone());
    }
    for (n, child) in new.into_iter().enumerate() {
        out.push(match sources[n] {
            Some(at) if taken[n] => old[at].clone(),
            Some(at) if kind(&old[at]) == kind(&child.value) => {
                rebuilt(child, &old[at], written.get(at), texts)
            }
            _ => child.value,
        });
        for (invisible, _) in kept.iter().filter(|(_, before)| *before == n + 1) {
            out.push(old[*invisible].clone());
        }
    }
    if out.is_empty() {
        out.extend(placeholders.into_iter().map(|child| child.value));
    }
    out
}

fn rebuilt(new: Parsed, old: &Value, written: Option<&Written>, texts: &Texts<'_>) -> Value {
    let mut value = new.value;
    if !CONTAINERS.contains(&kind(&value)) {
        return value;
    }
    let held = written.map_or(&[][..], |held| held.children.as_slice());
    value["content"] = Value::Array(merged(new.children, children(old), held, texts));
    if let Some(id) = old.get("attrs").and_then(|attrs| attrs.get("localId")) {
        value["attrs"]["localId"] = id.clone();
    }
    value
}

fn common(new: usize, old: usize, same: impl Fn(usize, usize) -> bool) -> Vec<(usize, usize)> {
    let width = old + 1;
    let mut best = vec![(0_u32, 0_u32); (new + 1) * width];
    for n in (0..new).rev() {
        for o in (0..old).rev() {
            let at = n * width + o;
            let (matched, paired) = best[at + width + 1];
            let taken = (matched + u32::from(same(n, o)), paired + 1);
            best[at] = taken.max(best[at + width]).max(best[at + 1]);
        }
    }
    let mut found = Vec::new();
    let (mut n, mut o) = (0, 0);
    while n < new && o < old {
        let at = n * width + o;
        let (matched, paired) = best[at + width + 1];
        let kept = same(n, o);
        if best[at] == (matched + u32::from(kept), paired + 1) {
            if kept {
                found.push((n, o));
            }
            n += 1;
            o += 1;
        } else if best[at + width] >= best[at + 1] {
            n += 1;
        } else {
            o += 1;
        }
    }
    found
}

fn partners(
    new: &[Parsed],
    old: &[Value],
    visible: &[usize],
    matches: &[(usize, usize)],
) -> Vec<Option<usize>> {
    let mut found = vec![None; new.len()];
    let (mut n, mut o) = (0, 0);
    let ends = matches
        .iter()
        .copied()
        .chain(std::iter::once((new.len(), visible.len())));
    for (next_new, next_old) in ends {
        let mut free: VecDeque<usize> = visible
            .get(o..next_old)
            .unwrap_or_default()
            .iter()
            .copied()
            .collect();
        for at in n..next_new {
            let wanted = kind(&new[at].value);
            if let Some(position) = free.iter().position(|held| kind(&old[*held]) == wanted) {
                found[at] = free.remove(position);
            }
        }
        for place in found[n..next_new].iter_mut().filter(|held| held.is_none()) {
            *place = free.pop_front();
        }
        n = next_new + 1;
        o = next_old + 1;
    }
    found
}

fn kept_invisible(old: usize, visible: &[usize], sources: &[Option<usize>]) -> Vec<(usize, usize)> {
    let place_of = |at: usize| sources.iter().position(|held| *held == Some(at));
    let mut found = Vec::new();
    for invisible in (0..old).filter(|at| !visible.contains(at)) {
        let next = visible.partition_point(|at| *at < invisible);
        let before = match next.checked_sub(1) {
            Some(o) => place_of(visible[o]).map(|n| n + 1),
            None => Some(0),
        };
        let after = match visible.get(next) {
            Some(at) => place_of(*at),
            None => Some(sources.len()),
        };
        if let (Some(before), Some(after)) = (before, after)
            && before == after
        {
            found.push((invisible, before));
        }
    }
    found
}

fn drop_repeated_ids(nodes: &mut [Value], seen: &mut HashSet<String>) {
    for node in nodes {
        if kind(node) == "mention"
            && let Some(id) = node["attrs"]["localId"].as_str().map(str::to_owned)
            && !seen.insert(id)
            && let Some(attrs) = node.get_mut("attrs").and_then(Value::as_object_mut)
        {
            attrs.remove("localId");
        }
        if let Some(content) = node.get_mut("content").and_then(Value::as_array_mut) {
            drop_repeated_ids(content, seen);
        }
    }
}
