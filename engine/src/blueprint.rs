//! Blueprint visual scripting: nodes + edges + NEX code generation.
//!
//! A Blueprint is a directed graph of typed nodes. `generate_nex` walks the
//! graph from the Event node and emits a NEX `main` that the studio can run via
//! `nex run`. This is the Phase 3 "visual scripting" foundation (Unreal-like).

use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    /// Entry point (one per graph).
    Event,
    /// `print("text")`.
    Print,
    /// `x = x + amount`.
    Move,
    /// `if cond { ... }` — two outputs (true/false).
    Branch,
    /// `spawn(name)` — emits a NEXSCENE line.
    Spawn,
}

impl NodeKind {
    pub fn label(self) -> &'static str {
        match self {
            NodeKind::Event => "Event",
            NodeKind::Print => "Print",
            NodeKind::Move => "Move",
            NodeKind::Branch => "Branch",
            NodeKind::Spawn => "Spawn",
        }
    }
}

#[derive(Clone, Debug)]
pub struct BlueprintNode {
    pub kind: NodeKind,
    /// Position on the canvas (editor only).
    pub x: f32,
    pub y: f32,
    /// Parameter: text for Print, amount for Move, name for Spawn.
    pub param: String,
}

#[derive(Clone, Debug, Default)]
pub struct Blueprint {
    pub nodes: Vec<BlueprintNode>,
    /// (from, from_port, to). Port 0 = exec out, 1 = true, 2 = false.
    pub edges: Vec<(usize, u8, usize)>,
    pub selected: Option<usize>,
}

impl Blueprint {
    pub fn new() -> Self {
        let mut b = Self::default();
        b.nodes.push(BlueprintNode {
            kind: NodeKind::Event,
            x: 40.0,
            y: 40.0,
            param: String::new(),
        });
        b
    }

    pub fn add(&mut self, kind: NodeKind, x: f32, y: f32) -> usize {
        self.nodes.push(BlueprintNode {
            kind,
            x,
            y,
            param: match kind {
                NodeKind::Print => "hello".to_string(),
                NodeKind::Move => "1".to_string(),
                NodeKind::Spawn => "Cube".to_string(),
                _ => String::new(),
            },
        });
        self.nodes.len() - 1
    }

    fn event_index(&self) -> Option<usize> {
        self.nodes.iter().position(|n| n.kind == NodeKind::Event)
    }

    /// Generate a NEX program from the graph.
    pub fn generate_nex(&self) -> String {
        let mut out = String::from("fn main():\n");
        let Some(start) = self.event_index() else {
            out.push_str("    print(\"empty blueprint\")\n");
            return out;
        };
        let mut visited = vec![false; self.nodes.len()];
        self.emit_node(start, 0, &mut out, &mut visited, 1);
        out
    }

    fn emit_node(
        &self,
        idx: usize,
        port: u8,
        out: &mut String,
        visited: &mut Vec<bool>,
        indent: usize,
    ) {
        if idx >= self.nodes.len() || visited[idx] {
            return;
        }
        visited[idx] = true;
        let node = &self.nodes[idx];
        let pad = "    ".repeat(indent);
        match node.kind {
            NodeKind::Event => {}
            NodeKind::Print => {
                out.push_str(&format!("{pad}print(\"{}\")\n", node.param));
            }
            NodeKind::Move => {
                out.push_str(&format!("{pad}var x = 0.0\n"));
                out.push_str(&format!("{pad}x = x + {}\n", node.param));
                out.push_str(&format!("{pad}print(\"x=\" + to_string(x))\n"));
            }
            NodeKind::Spawn => {
                out.push_str(&format!(
                    "{pad}print(\"NEXSCENE {} cube 0 0 0\")\n",
                    node.param
                ));
            }
            NodeKind::Branch => {
                out.push_str(&format!("{pad}if true:\n"));
                for (from, p, to) in &self.edges {
                    if *from == idx && *p == 1 {
                        self.emit_node(*to, 0, out, visited, indent + 1);
                    }
                }
                out.push_str(&format!("{pad}else:\n"));
                for (from, p, to) in &self.edges {
                    if *from == idx && *p == 2 {
                        self.emit_node(*to, 0, out, visited, indent + 1);
                    }
                }
                return;
            }
        }
        // Follow exec-out edges (port 0).
        for (from, p, to) in &self.edges {
            if *from == idx && *p == 0 {
                self.emit_node(*to, 0, out, visited, indent);
            }
        }
        let _ = port;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_blueprint_generates_main() {
        let b = Blueprint::new();
        let nex = b.generate_nex();
        assert!(nex.contains("fn main()"));
    }

    #[test]
    fn print_node_emits_print() {
        let mut b = Blueprint::new();
        let p = b.add(NodeKind::Print, 200.0, 40.0);
        b.edges.push((0, 0, p));
        let nex = b.generate_nex();
        assert!(nex.contains("print(\"hello\")"));
    }

    #[test]
    fn spawn_emits_nexscene() {
        let mut b = Blueprint::new();
        let s = b.add(NodeKind::Spawn, 200.0, 40.0);
        b.nodes[s].param = "Cube".to_string();
        b.edges.push((0, 0, s));
        let nex = b.generate_nex();
        assert!(nex.contains("NEXSCENE Cube cube 0 0 0"));
    }

    #[test]
    fn chain_runs_in_order() {
        let mut b = Blueprint::new();
        let p1 = b.add(NodeKind::Print, 200.0, 40.0);
        b.nodes[p1].param = "a".to_string();
        let p2 = b.add(NodeKind::Print, 360.0, 40.0);
        b.nodes[p2].param = "b".to_string();
        b.edges.push((0, 0, p1));
        b.edges.push((p1, 0, p2));
        let nex = b.generate_nex();
        let ia = nex.find("print(\"a\")").unwrap();
        let ib = nex.find("print(\"b\")").unwrap();
        assert!(ia < ib);
    }
}