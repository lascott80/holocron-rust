//! Split-pane layout tree (`UI-40`, `UI-47`), mirroring `src/core/layout.ts`.

use serde::{Deserialize, Serialize};

pub const MAIN_PANE: &str = "main";
pub const MAX_PANES: usize = 8;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LayoutNode {
    Pane {
        id: String,
        path: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        linked: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        mode: Option<String>,
    },
    Split {
        id: String,
        direction: String,
        children: Vec<LayoutNode>,
        ratios: Vec<f64>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Layout {
    pub root: LayoutNode,
    pub focused: String,
}

impl Layout {
    pub fn single_pane() -> Self {
        Self {
            root: LayoutNode::Pane {
                id: MAIN_PANE.to_string(),
                path: None,
                linked: None,
                mode: None,
            },
            focused: MAIN_PANE.to_string(),
        }
    }

    pub fn leaves(&self) -> Vec<(String, Option<String>, bool, Option<String>)> {
        let mut out = Vec::new();
        collect_leaves(&self.root, &mut out);
        out
    }

    pub fn pane_count(&self) -> usize {
        self.leaves().len()
    }

    pub fn has_pane(&self, id: &str) -> bool {
        self.leaves().iter().any(|(pid, _, _, _)| pid == id)
    }

    pub fn split_pane(
        &mut self,
        target_id: &str,
        direction: &str,
        new_id: String,
        path: Option<String>,
        before: bool,
        linked: Option<bool>,
        mode: Option<String>,
    ) -> bool {
        if !self.has_pane(target_id) || self.pane_count() >= MAX_PANES {
            return false;
        }
        let new_leaf = LayoutNode::Pane {
            id: new_id.clone(),
            path,
            linked,
            mode,
        };
        let split_id = format!("split-{new_id}");
        if insert_into(&mut self.root, target_id, direction, new_leaf, before, &split_id) {
            self.focused = new_id;
            true
        } else {
            false
        }
    }

    pub fn remove_pane(&mut self, id: &str) -> bool {
        if id == MAIN_PANE || !self.has_pane(id) {
            return false;
        }
        if let Some(next_root) = remove_from(self.root.clone(), id) {
            self.root = next_root;
            if !self.has_pane(&self.focused) {
                self.focused = MAIN_PANE.to_string();
            }
            true
        } else {
            false
        }
    }

    pub fn set_pane_path(&mut self, id: &str, path: Option<String>) -> bool {
        update_leaf(&mut self.root, id, |p, _, _| *p = path.clone())
    }

    pub fn set_pane_linked(&mut self, id: &str, linked: bool) -> bool {
        update_leaf(&mut self.root, id, |_, l, _| *l = if linked { Some(true) } else { None })
    }

    pub fn set_pane_mode(&mut self, id: &str, mode: Option<String>) -> bool {
        update_leaf(&mut self.root, id, |_, _, m| *m = mode.clone())
    }

    pub fn set_ratios(&mut self, split_id: &str, ratios: Vec<f64>) -> bool {
        update_ratios(&mut self.root, split_id, &ratios)
    }
}

fn collect_leaves(node: &LayoutNode, out: &mut Vec<(String, Option<String>, bool, Option<String>)>) {
    match node {
        LayoutNode::Pane { id, path, linked, mode } => {
            out.push((id.clone(), path.clone(), linked.unwrap_or(false), mode.clone()));
        }
        LayoutNode::Split { children, .. } => {
            for c in children {
                collect_leaves(c, out);
            }
        }
    }
}

fn insert_into(
    node: &mut LayoutNode,
    target_id: &str,
    direction: &str,
    leaf: LayoutNode,
    before: bool,
    split_id: &str,
) -> bool {
    match node {
        LayoutNode::Pane { id, .. } => {
            if id == target_id {
                let existing = node.clone();
                let children = if before { vec![leaf, existing] } else { vec![existing, leaf] };
                *node = LayoutNode::Split {
                    id: split_id.to_string(),
                    direction: direction.to_string(),
                    children,
                    ratios: vec![0.5, 0.5],
                };
                true
            } else {
                false
            }
        }
        LayoutNode::Split { direction: dir, children, ratios, .. } => {
            if dir == direction {
                if let Some(pos) = children.iter().position(|c| matches!(c, LayoutNode::Pane { id, .. } if id == target_id)) {
                    let share = ratios.get(pos).copied().unwrap_or(1.0 / children.len().max(1) as f64);
                    let half = share / 2.0;
                    if pos < ratios.len() {
                        ratios[pos] = half;
                    }
                    let insert_pos = if before { pos } else { pos + 1 };
                    children.insert(insert_pos, leaf);
                    ratios.insert(insert_pos, half);
                    return true;
                }
            }
            for child in children.iter_mut() {
                if insert_into(child, target_id, direction, leaf.clone(), before, split_id) {
                    return true;
                }
            }
            false
        }
    }
}

fn remove_from(node: LayoutNode, target_id: &str) -> Option<LayoutNode> {
    match node {
        LayoutNode::Pane { id, .. } => {
            if id == target_id {
                None
            } else {
                Some(LayoutNode::Pane { id, path: None, linked: None, mode: None })
            }
        }
        LayoutNode::Split { id, direction, children, ratios } => {
            let mut next_children = Vec::new();
            let mut next_ratios = Vec::new();
            for (c, r) in children.into_iter().zip(ratios.into_iter().chain(std::iter::repeat(1.0))) {
                match c {
                    LayoutNode::Pane { id: ref pid, .. } if pid == target_id => continue,
                    other => {
                        if let Some(kept) = match other {
                            LayoutNode::Pane { .. } => Some(other),
                            split => remove_from(split, target_id),
                        } {
                            next_children.push(kept);
                            next_ratios.push(r);
                        }
                    }
                }
            }
            if next_children.is_empty() {
                None
            } else if next_children.len() == 1 {
                Some(next_children.remove(0))
            } else {
                let sum: f64 = next_ratios.iter().sum();
                if sum > 0.0 {
                    for r in &mut next_ratios {
                        *r /= sum;
                    }
                }
                Some(LayoutNode::Split {
                    id,
                    direction,
                    children: next_children,
                    ratios: next_ratios,
                })
            }
        }
    }
}

fn update_leaf<F: Fn(&mut Option<String>, &mut Option<bool>, &mut Option<String>)>(
    node: &mut LayoutNode,
    target_id: &str,
    f: F,
) -> bool {
    update_leaf_ref(node, target_id, &f)
}

fn update_leaf_ref<F: Fn(&mut Option<String>, &mut Option<bool>, &mut Option<String>)>(
    node: &mut LayoutNode,
    target_id: &str,
    f: &F,
) -> bool {
    match node {
        LayoutNode::Pane { id, path, linked, mode } => {
            if id == target_id {
                f(path, linked, mode);
                true
            } else {
                false
            }
        }
        LayoutNode::Split { children, .. } => children.iter_mut().any(|c| update_leaf_ref(c, target_id, f)),
    }
}

fn update_ratios(node: &mut LayoutNode, split_id: &str, new_ratios: &[f64]) -> bool {
    match node {
        LayoutNode::Pane { .. } => false,
        LayoutNode::Split { id, children, ratios, .. } => {
            if id == split_id && new_ratios.len() == children.len() {
                let sum: f64 = new_ratios.iter().copied().filter(|r| r.is_finite() && *r > 0.0).sum();
                if sum > 0.0 {
                    *ratios = new_ratios
                        .iter()
                        .map(|&r| if r.is_finite() && r > 0.0 { r / sum } else { 0.05 })
                        .collect();
                    return true;
                }
            }
            children.iter_mut().any(|c| update_ratios(c, split_id, new_ratios))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_and_removes_panes_cleanly() {
        let mut layout = Layout::single_pane();
        assert!(layout.split_pane(MAIN_PANE, "row", "p1".into(), Some("A.md".into()), false, None, None));
        assert_eq!(layout.pane_count(), 2);
        assert!(layout.split_pane("p1", "row", "p2".into(), Some("B.md".into()), false, None, None));
        assert_eq!(layout.pane_count(), 3);
        assert!(layout.remove_pane("p1"));
        assert_eq!(layout.pane_count(), 2);
        assert!(layout.remove_pane("p2"));
        assert_eq!(layout.pane_count(), 1);
        assert!(!layout.remove_pane(MAIN_PANE));
    }
}
